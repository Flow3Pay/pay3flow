# frozen_string_literal: true

require "yaml"
require "json"
require "digest"

module Pay3flow
  module Backend
    ROLES = %w[swap users otc b2b].freeze
    LABEL = "app.kubernetes.io/name"

    module_function

    # The same transformation handles a fresh installation and a migration
    # from the existing Deployment, including operator-managed volume mounts.
    def resources(base)
      namespace = base.fetch("metadata").fetch("namespace")
      resources = ROLES.flat_map do |role|
        name = "pay3flow-#{role}"
        labels = { LABEL => name }
        deployment = JSON.parse(JSON.generate(base))
        deployment.delete("status")
        deployment["metadata"] = { "name" => name, "namespace" => namespace, "labels" => labels.dup }
        spec = deployment.fetch("spec")
        spec["selector"] = { "matchLabels" => labels.dup }
        template = spec.fetch("template")
        template.fetch("metadata").fetch("labels").merge!(labels)
        pod = template.fetch("spec")
        container = pod.fetch("containers").find { |entry| entry["name"] == "backend" }
        container["image"] = container.fetch("image").sub(%r{/backend:([^/]+)$}) { "/#{role}:#{$1}" }
        container.delete("command")
        container.delete("args")
        container.fetch("env").select! { |entry| needs?(role, entry.fetch("name")) }
        # A deployment being split may predate the vault settings.
        if %w[otc users].include?(role)
          %w[OTC_FEE_RECIPIENTS OTC_INTENTS_VAULT OTC_INTENTS_SWAP_VAULT OTC_VERIFIER_TOKEN].each do |key|
            next unless needs?(role, key)
            next if container["env"].any? { |entry| entry["name"] == key }
            ref = { "name" => "pay3flow-secrets", "key" => key, "optional" => true }
            container["env"] << { "name" => key, "valueFrom" => { "secretKeyRef" => ref } }
          end
        end
        unless role == "swap"
          # SWAP owns the schema. Never run workers against a brand-new database.
          (pod["initContainers"] ||= []) << {
            "name" => "wait-for-schema", "image" => "busybox:1.37",
            "command" => ["sh", "-ec", "until wget -qO- http://pay3flow-swap:8080/health/ready; do sleep 2; done"]
          }
        end
        service = {
          "apiVersion" => "v1", "kind" => "Service",
          "metadata" => { "name" => name, "namespace" => namespace },
          "spec" => { "selector" => labels, "ports" => [{ "name" => "http", "port" => 8080, "targetPort" => "http" }] }
        }
        [service, deployment]
      end
      config = File.read(File.join(__dir__, "backend.Caddyfile"))
      gateway = YAML.load_stream(File.read(File.join(__dir__, "gateway.yaml")))
      gateway.each { |resource| resource["metadata"]["namespace"] = namespace }
      gateway.first["data"] = { "Caddyfile" => config }
      gateway.last["spec"]["template"]["metadata"]["annotations"] = {
        "pay3flow.io/routes" => Digest::SHA256.hexdigest(config)
      }
      YAML.dump_stream(*(resources + gateway)).delete_prefix("---\n").chomp
    end

    def needs?(role, key)
      case key
      when /^OTC_TREASURY_KEY_/, "OTC_OBSERVER_FUNCTION_KEY", "OTC_LEGACY_DRAIN" then false
      when "OTC_INTENTS_VAULT", "OTC_INTENTS_SWAP_VAULT", "OTC_FEE_RECIPIENTS" then %w[otc users].include?(role)
      when "OTC_VERIFIER_TOKEN" then role == "otc"
      when /^OTC_INTENTS_/ then false
      when /^TG_/ then role == "users"
      when "NEAR_INTENTS_JWT" then role != "users"
      when "ADMIN_TOKEN", "REDIS_URL", "BESTCHANGE_API_KEY", "SYMBIOSIS_PARTNER_ID",
           "ZEROX_API_KEY", /^CRYPTO_OFFICE_/, "BARTER_API_KEY" then role == "swap"
      else true
      end
    end
  end
end
