//! Port of Vencord's FakeNitro: converts custom and animated emojis into
//! Discord CDN links before messages are sent or edited.

use crate::{Cx, Plugin, PluginMeta, SettingDef};
use discord::model::{Id, OutgoingMessage};
use regex::{Captures, Regex};
use std::sync::OnceLock;
use url::Url;

pub struct FakeNitro;

struct Config<'a> {
    enabled: bool,
    size: &'a str,
    use_hyperlinks: bool,
    hyperlink_text: &'a str,
}

fn emoji_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)<(a)?:([a-zA-Z0-9_]+):(\d+)>").expect("valid regex"))
}

fn get_word_boundary(text: &str, byte_idx: usize, before: bool) -> &'static str {
    if before {
        if byte_idx == 0 || text[..byte_idx].ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        }
    } else if byte_idx >= text.len() || text[byte_idx..].starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    }
}

fn transform_text(text: &str, cfg: &Config<'_>) -> String {
    if !cfg.enabled {
        return text.to_string();
    }

    let size = cfg.size.trim();
    let size = if size.is_empty() { "48" } else { size };

    let template = if cfg.hyperlink_text.is_empty() {
        "{{NAME}}"
    } else {
        cfg.hyperlink_text
    };

    emoji_regex()
        .replace_all(text, |caps: &Captures| {
            let full = caps.get(0).unwrap();
            let start = full.start();
            let end = full.end();

            // Ne pas transformer les emojis échappés avec un antislash (\<:nom:id>)
            if start > 0 && text.as_bytes()[start - 1] == b'\\' {
                return full.as_str().to_string();
            }

            let is_animated = caps.get(1).is_some();
            let name = &caps[2];
            let id = &caps[3];

            let ext = if is_animated { "gif" } else { "webp" };
            let mut url = Url::parse(&format!("https://discordapp.com{id}.{ext}"))
                .expect("valid discord cdn url");

            url.query_pairs_mut()
                .append_pair("size", size)
                .append_pair("name", name)
                .append_pair("lossless", "true");

            let formatted = if cfg.use_hyperlinks {
                let label = template.replace("{{NAME}}", name);
                format!("[{label}]({url})")
            } else {
                url.to_string()
            };

            let prefix = get_word_boundary(text, start, true);
            let suffix = get_word_boundary(text, end, false);

            format!("{prefix}{formatted}{suffix}")
        })
        .into_owned()
}

impl Plugin for FakeNitro {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "FakeNitro",
            name: "FakeNitro",
            description: "Allows sending custom and animated emojis as CDN links without Nitro.",
            authors: &["Vendicated", "RustCord"],
            vencord_equivalent: Some("FakeNitro"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::bool(
                "enableEmojiBypass",
                "Enable emoji bypass",
                "Convert custom and animated emojis into CDN links when sending messages.",
                true,
            ),
            SettingDef::text(
                "emojiSize",
                "Emoji size (px)",
                "Size of the emojis when sending (e.g. 16, 32, 48, 64, 128).",
                "48",
                false,
            ),
            SettingDef::bool(
                "useHyperLinks",
                "Use hyperlinks",
                "Whether to format fake emojis as [name](url) markdown hyperlinks.",
                true,
            ),
            SettingDef::text(
                "hyperLinkText",
                "Hyperlink text",
                "What text the hyperlink should use. {{NAME}} will be replaced with the emoji name.",
                "{{NAME}}",
                false,
            ),
            SettingDef::bool(
                "transformEdits",
                "Transform edited messages",
                "Also convert custom emojis when editing an existing message.",
                true,
            ),
        ]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let size = cx.settings.text("emojiSize");
        let hyperlink_text = cx.settings.text("hyperLinkText");
        let cfg = Config {
            enabled: cx.settings.bool("enableEmojiBypass"),
            size: &size,
            use_hyperlinks: cx.settings.bool("useHyperLinks"),
            hyperlink_text: &hyperlink_text,
        };

        msg.content = transform_text(&msg.content, &cfg);
        true
    }

    fn before_edit(&mut self, cx: &Cx, _channel: Id, content: &mut String) -> bool {
        if cx.settings.bool("transformEdits") {
            let size = cx.settings.text("emojiSize");
            let hyperlink_text = cx.settings.text("hyperLinkText");
            let cfg = Config {
                enabled: cx.settings.bool("enableEmojiBypass"),
                size: &size,
                use_hyperlinks: cx.settings.bool("useHyperLinks"),
                hyperlink_text: &hyperlink_text,
            };

            *content = transform_text(content, &cfg);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_cfg() -> Config<'static> {
        Config {
            enabled: true,
            size: "48",
            use_hyperlinks: true,
            hyperlink_text: "{{NAME}}",
        }
    }

    #[test]
    fn converts_static_and_animated_emojis() {
        let out = transform_text("salut <:pepe:123456> et <a:dance:789012>", &default_cfg());
        assert_eq!(
            out,
            "salut [pepe](https://discordapp.com) et [dance](https://discordapp.com)"
        );
    }

    #[test]
    fn adds_word_boundaries_when_attached_to_text() {
        let out = transform_text("hello<:wave:111>world", &default_cfg());
        assert_eq!(
            out,
            "hello [wave](https://discordapp.com) world"
        );
    }

    #[test]
    fn ignores_escaped_emojis() {
        let out = transform_text(r"test \<:wave:111>", &default_cfg());
        assert_eq!(out, r"test \<:wave:111>");
    }

    #[test]
    fn plain_url_mode() {
        let cfg = Config {
            use_hyperlinks: false,
            ..default_cfg()
        };
        let out = transform_text("<a:cat:999>", &cfg);
        assert_eq!(
            out,
            "https://discordapp.com"
        );
    }
}
