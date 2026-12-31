// Focused local Vite server for OTC Playwright checks in small containers.
// Avoid discovering and pre-bundling all the optional wallet SDKs.
import { createServer } from "../pay3flow-svelte-frontend/node_modules/vite/dist/node/index.js"
import { fileURLToPath } from "node:url"
process.chdir(fileURLToPath(new URL("../pay3flow-svelte-frontend/", import.meta.url)))
const server = await createServer({
  optimizeDeps: {
    noDiscovery: true,
    include: [
      "buffer", "klinecharts", "@wagmi/core", "viem", "viem/chains", "@reown/appkit/networks", "jsqr",
      "@near-wallet-selector/core", "@near-wallet-selector/my-near-wallet", "@near-wallet-selector/here-wallet",
      "@near-wallet-selector/meteor-wallet", "@near-wallet-selector/modal-ui", "@near-js/transactions", "@ton/core",
    ],
  },
  plugins: [{
    name: "disable-location-in-otc-tests",
    enforce: "pre",
    transform(code, id) {
      if (id.endsWith("/anonymous-user.ts")) return code.replace(/https:\/\/ipwho\.is\/[^"]+/, "data:application/json,{}")
    },
  }],
  server: { host: "127.0.0.1", port: 3000, strictPort: true },
})
await server.listen()
server.printUrls()
