//! Deterministic wallet avatars.
//!
//! The address is the only identity every offer row and deal row can reproduce
//! without a join, so the avatar is derived from it. The public key is stored
//! next to the avatar for future wallet-level identity checks, not mixed into
//! the picture: a seller address in the orderbook must always render the same
//! image as that wallet in the menu.
use super::{
    error::{invalid, Result},
    repo, Service,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use deadpool_postgres::GenericClient;
use md5::{Digest, Md5};
use serde_json::{json, Value};
use std::fmt::Write as _;

const GRID: usize = 5;
const SIZE: usize = 420;
const PADDING: usize = 42;
const MAX_AVATAR_BYTES: usize = 24 * 1024;
const AVATAR_PREFIX: &str = "data:image/svg+xml;base64,";

/// Stable SVG data URI for a wallet address.
pub(crate) fn identicon(address: &str) -> String {
    let svg = identicon_svg(address);
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
}

/// SVG version of the deterministic identicon, shared with Telegram delivery.
pub(crate) fn identicon_svg(address: &str) -> String {
    let normalized = address.trim().to_ascii_lowercase();
    let digest = Md5::digest(normalized.as_bytes());
    let mut nibbles = [0u8; 32];
    for (byte_index, byte) in digest.iter().enumerate() {
        nibbles[byte_index * 2] = byte >> 4;
        nibbles[byte_index * 2 + 1] = byte & 0x0f;
    }

    let mut grid = [[false; GRID]; GRID];
    for index in 0..15 {
        let column = [2usize, 1, 0][index / GRID];
        let row = index % GRID;
        let filled = nibbles[index] % 2 == 0;
        grid[row][column] = filled;
        grid[row][GRID - 1 - column] = filled;
    }

    let hue = bits(&nibbles, 100, 12) as f64 / 4095.0 * 360.0;
    let saturation = 42.0 + bits(&nibbles, 112, 8) as f64 / 255.0 * 22.0;
    let lightness = 43.0 + bits(&nibbles, 120, 8) as f64 / 255.0 * 17.0;
    let (red, green, blue) = hsl(hue, saturation, lightness);

    let cell = (SIZE - PADDING * 2) as f64 / GRID as f64;
    let mut cells = String::new();
    for (row, line) in grid.iter().enumerate() {
        for (column, filled) in line.iter().enumerate() {
            if *filled {
                write!(
                    cells,
                    "<rect x=\"{}\" y=\"{}\" width=\"{cell}\" height=\"{cell}\"/>",
                    PADDING as f64 + column as f64 * cell,
                    PADDING as f64 + row as f64 * cell
                )
                .expect("writing to a String cannot fail");
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{SIZE}\" height=\"{SIZE}\" viewBox=\"0 0 {SIZE} {SIZE}\" shape-rendering=\"crispEdges\"><g fill=\"rgb({red},{green},{blue})\">{cells}</g></svg>"
    )
}

/// A wallet linked after the user visited the studio should inherit their
/// chosen picture. Historical accounts can have a mix of defaults and edits.
pub(super) fn custom_avatar(
    avatars: &std::collections::HashMap<(String, String), String>,
) -> Option<&String> {
    avatars
        .iter()
        .filter(|((_, address), avatar)| **avatar != identicon(address))
        .min_by_key(|(key, _)| *key)
        .map(|(_, avatar)| avatar)
}

/// Re-proving refreshes the public key without resetting an existing image.
pub(crate) async fn record(
    client: &impl GenericClient,
    actor: &str,
    chain: &str,
    address: &str,
    public_key: Option<&str>,
) -> Result<()> {
    let address = address.trim();
    let public_key = public_key.map(|key| {
        key.trim()
            .strip_prefix("0x")
            .unwrap_or(key.trim())
            .to_ascii_lowercase()
    });
    let avatars = repo::avatar::actor_avatars(client, actor).await?;
    let avatar = custom_avatar(&avatars)
        .cloned()
        .unwrap_or_else(|| identicon(address));
    repo::avatar::record_avatar(client, chain, address, &public_key, &avatar).await?;
    Ok(())
}

/// The studio sends the SVG it already rendered so every client shows exactly
/// the same image. Accept only our small, self-contained SVG shape.
fn validate_avatar(value: &str) -> Result<()> {
    if value.len() > MAX_AVATAR_BYTES * 2 {
        return Err(invalid("avatar image is too large"));
    }
    let encoded = value
        .strip_prefix(AVATAR_PREFIX)
        .ok_or_else(|| invalid("avatar must be an SVG data URI"))?;
    let decoded = STANDARD
        .decode(encoded)
        .map_err(|_| invalid("avatar is not valid base64"))?;
    if decoded.len() > MAX_AVATAR_BYTES {
        return Err(invalid("avatar image is too large"));
    }
    let svg = std::str::from_utf8(&decoded).map_err(|_| invalid("avatar is not valid UTF-8"))?;
    let trimmed = svg.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("<svg")
        || !lower.ends_with("</svg>")
        || [
            "<script",
            "<foreignobject",
            "<image",
            "<use",
            "javascript:",
            " href=",
            " xlink:href=",
        ]
        .iter()
        .any(|forbidden| lower.contains(forbidden))
        || has_event_handler(&lower)
    {
        return Err(invalid("avatar SVG contains unsupported content"));
    }
    Ok(())
}

/// Reject any `on<name>=` attribute, not only the common three, so future
/// browsers cannot turn a stored profile image into an active document.
fn has_event_handler(svg: &str) -> bool {
    svg.match_indices("on").any(|(index, _)| {
        let rest = &svg[index + 2..];
        let name_len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        name_len >= 2 && rest[name_len..].trim_start().starts_with('=')
    })
}

impl Service {
    /// Store one studio image for every wallet attached to the session actor.
    pub(crate) async fn set_avatar(&self, actor: &str, avatar: &str) -> Result<Value> {
        validate_avatar(avatar)?;
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        let wallets = repo::avatar::actor_wallets(&tx, actor).await?;
        if wallets.is_empty() {
            return Err(invalid("Verify a wallet before changing its avatar."));
        }
        for (chain, address) in &wallets {
            repo::avatar::set_avatar(&tx, chain, address, avatar).await?;
        }
        tx.commit().await?;
        Ok(json!({
            "avatar": avatar,
            "wallets": wallets.into_iter().map(|(chain, address)| json!({
                "chain": chain,
                "address": address,
                "avatar": avatar,
            })).collect::<Vec<_>>(),
        }))
    }
}

fn bits(nibbles: &[u8], start: usize, length: usize) -> u32 {
    let mut value = 0;
    for index in start..start + length {
        value = (value << 1) | u32::from((nibbles[index / 8] >> (7 - index % 8)) & 1);
    }
    value
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> (u8, u8, u8) {
    let saturation = saturation / 100.0;
    let lightness = lightness / 100.0;
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (red, green, blue) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let offset = lightness - chroma / 2.0;
    let channel = |value: f64| ((value + offset) * 255.0).round().clamp(0.0, 255.0) as u8;
    (channel(red), channel(green), channel(blue))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identicon_is_deterministic_and_embeddable() {
        let avatar =
            identicon("0:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        assert_eq!(
            avatar,
            identicon("0:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
        );
        assert_ne!(
            avatar,
            identicon("0:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        assert!(avatar.starts_with("data:image/svg+xml;base64,"));
    }

    #[test]
    fn custom_avatar_validation_accepts_generated_svg_only() {
        let avatar =
            identicon("0:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        assert!(validate_avatar(&avatar).is_ok());
        assert!(validate_avatar("https://example.com/a.png").is_err());
        let encoded = avatar.strip_prefix(AVATAR_PREFIX).unwrap();
        let decoded = STANDARD.decode(encoded).unwrap();
        let svg = String::from_utf8(decoded).unwrap();
        let injected_svg = svg.replace("</g>", "</g><script>alert(1)</script>");
        let injected = format!("{}{}", AVATAR_PREFIX, STANDARD.encode(injected_svg));
        assert!(validate_avatar(&injected).is_err());
        let foreign_svg = svg.replace("<g ", "<g onload=\"x\" ");
        let foreign = format!("{}{}", AVATAR_PREFIX, STANDARD.encode(foreign_svg));
        assert!(validate_avatar(&foreign).is_err());
    }
}
