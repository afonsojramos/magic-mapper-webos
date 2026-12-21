use super::*;

impl Model {
    pub(super) fn discovery_failure(&mut self, target: bool, error: &str) -> bool {
        let title = match error {
            "timeout" => "No button detected",
            "remote_missing" => "Reconnect your remote",
            "ir_busy" => "Another app is using the remote",
            "unsupported" => "Try a different button",
            _ => return false,
        };
        let mut panel = Panel::new(
            "",
            title,
            if error == "ir_busy" {
                "Turn off the other mapper before trying again."
            } else {
                ""
            },
            vec![
                Row::new("Retry", "", Op::Request(Request::Discover { target })),
                Row::new(
                    if target {
                        "Copy a button by name"
                    } else {
                        "Choose a button by name"
                    },
                    "",
                    Op::ListButtons(target),
                ),
            ],
        );
        panel.retry_discovery = true;
        self.panels.push(panel);
        true
    }

    pub(super) fn detected(&mut self, target: bool, reply: &Value) {
        let key = text(&reply["button"]);
        let Some(number) = code(key).filter(|n| reply["code"] == *n) else {
            self.error = format!("Key {} is not supported.", reply["code"]);
            return;
        };
        let detected = format!("Key {number}");
        let named = !key.starts_with("code_") || numeric_label(key).is_some();
        self.picked(key, target);
        if target && self.error.is_empty() {
            // Target discovery immediately saves, so retain the result for the receipt.
            self.pending_target = Some(if named {
                format!("Copies {detected} · Often labeled {}", label(key))
            } else {
                format!("Copies {detected}")
            });
        } else if !target && let Some(panel) = self.panels.last_mut() {
            panel.eyebrow = detected.to_uppercase();
            if named {
                panel.hint = if self.status["config"].get(key).is_some() {
                    format!("Labels vary by region. {}", panel.hint)
                } else {
                    format!(
                        "Often labeled {}. Labels vary by remote and region.",
                        label(key)
                    )
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> Value {
        json!({"status":{"installed":true,"active":true,"config":{},"settings":{"ir_input_enabled":true}}})
    }

    #[test]
    fn only_a_fresh_install_starts_discovery() {
        for first in [true, false] {
            let mut m = Model::new();
            m.next.take();
            let mut reply = running();
            reply["firstSetup"] = json!(first);
            m.complete(Request::Install, Ok(reply));
            assert_eq!(
                matches!(m.next, Some(Request::Discover { target: false })),
                first
            );
            assert_eq!(m.busy, first);
            if first {
                let req = m.next.take().unwrap();
                m.complete(req, Err("cancelled".into()));
                assert!(m.panels.is_empty() && m.error.is_empty() && m.running());
            }
        }
    }

    #[test]
    fn both_receivers_open_the_same_button_without_a_settings_write() {
        for launcher in [false, true] {
            for source in ["ir", "bluetooth"] {
                let mut m = if launcher {
                    Model::launcher()
                } else {
                    Model::new()
                };
                m.next.take();
                let mut reply = running();
                reply["firstSetup"] = json!(true);
                m.complete(Request::Install, Ok(reply));
                let request = m.next.take().unwrap();
                m.complete(
                    request,
                    Ok(json!({"button":"home","code":773,"source":source})),
                );
                assert_eq!(m.source, "home");
                assert_eq!(m.panels.len(), 1);
                assert_eq!(m.panels[0].eyebrow, "KEY 773");
                assert!(!m.busy && m.next.is_none());
            }
        }
    }

    #[test]
    fn failed_discovery_recovers_without_collecting_more_panels() {
        let mut m = Model::new();
        m.next.take();
        m.complete(Request::Status, Ok(running()));
        for reason in ["timeout", "ir_busy", "remote_missing", "unsupported"] {
            m.complete(Request::Discover { target: false }, Err(reason.into()));
            assert!(m.error.is_empty());
            assert_eq!(m.panels.len(), 1);
            m.activate();
            assert!(matches!(
                m.next.take(),
                Some(Request::Discover { target: false })
            ));
            assert!(m.panels.is_empty());
        }
        m.complete(Request::Discover { target: false }, Err("timeout".into()));
        m.select(1);
        m.activate();
        assert_eq!(m.panels.len(), 1);
        assert!(
            m.rows()
                .iter()
                .any(|r| matches!(r.op, Op::Pick("back", false)))
        );
    }
}
