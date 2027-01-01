//! One set of local product marks for the desktop and companion clients.
//! The path is also the allowlist for requests to the companion HTTP server.
pub(crate) struct Icon {
    pub id: &'static str,
    pub path: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! mark {
    ($id:literal, $extension:literal) => {
        Icon {
            id: $id,
            path: concat!("agents/", $id, ".", $extension),
            bytes: include_bytes!(concat!("../../mobile/web/agents/", $id, ".", $extension)),
        }
    };
}

pub(crate) const ICONS: &[Icon] = &[
    mark!("agy", "png"),
    mark!("codex", "png"),
    mark!("claude", "svg"),
    mark!("kimi", "png"),
    mark!("grok", "svg"),
    mark!("mcode", "png"),
    mark!("zcode", "png"),
    mark!("qoder", "png"),
    mark!("traecli", "svg"),
    mark!("pi", "svg"),
    mark!("gemini", "png"),
    mark!("opencode", "svg"),
    mark!("cursor-agent", "svg"),
    mark!("qwen", "png"),
    mark!("dsh", "svg"),
];

pub(crate) fn by_path(path: &str) -> Option<&'static Icon> {
    ICONS.iter().find(|icon| icon.path == path)
}

#[cfg(test)]
mod tests {
    use super::{ICONS, by_path};
    use crate::agents::{AGENTS, SHELL};

    #[test]
    fn every_agent_has_one_embedded_product_mark() {
        assert_eq!(ICONS.len(), AGENTS.len());
        for agent in AGENTS {
            let mut matches = ICONS.iter().filter(|icon| icon.id == agent.id);
            let mark = matches
                .next()
                .unwrap_or_else(|| panic!("missing icon for {}", agent.id));
            assert!(matches.next().is_none());
            assert!(by_path(mark.path).is_some());
            assert!(!mark.bytes.is_empty());
        }
        assert!(ICONS.iter().all(|icon| icon.id != SHELL.id));
    }
}
