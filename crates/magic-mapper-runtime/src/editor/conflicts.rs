use super::*;
use crate::{diagnostics::Report, recovery::Change};

impl Model {
    /// Standalone hosts pair this confirmation with the next Status request.
    /// Launcher models never produce a startup write.
    pub fn startup_confirmation(&self) -> Option<&str> {
        self.startup_request.as_deref()
    }

    pub(super) fn activate_startup(&mut self) {
        let Some(p) = self.panels.last() else { return };
        if let Some(action) = p.startup.get(p.focus).cloned() {
            let (title, hint) = match action.change {
                Change::DisableMapper => (
                    "Disable Magic Mapper?",
                    "Stop the mapper and remove its startup hook. Set up the mapper again to use your saved mappings.",
                ),
                Change::Disable => (
                    "Disable at startup?",
                    "Move this script to a private backup. Fully restart the TV to stop the other mapper.",
                ),
                Change::Restore => (
                    "Restore at startup?",
                    "Return this script to startup. Fully restart the TV to run it.",
                ),
            };
            let mut panel = Panel::new(
                "Startup",
                title,
                &format!("{} · {hint}", action.filename),
                vec![
                    Row::new("Cancel", "", Op::Back),
                    Row::new("Confirm", "", Op::Info),
                ],
            );
            panel.confirmation = Some(action);
            self.panels.push(panel);
        } else if let Some(action) = &p.confirmation
            && p.focus == 1
        {
            self.startup_request = Some(action.digest.clone());
            self.request(Request::Status);
        }
    }

    pub fn mapper_warning(&self) -> Option<&'static str> {
        if self.launcher || self.status.is_null() {
            return None;
        }
        match self.diagnostics {
            Some(d) if d.detected() => {
                Some("Other mapper detected · Open Settings to review startup")
            }
            None => Some("Mapper check unavailable · Try again in Settings"),
            _ => None,
        }
    }

    pub(super) fn diagnostics_row(&self) -> Row {
        let detail = match self.diagnostics {
            None => "Check unavailable. Try again.",
            Some(d) if d.detected() => "Review startup and session details",
            Some(_) if self.startup.iter().any(|a| a.change == Change::Restore) => {
                "Restore a disabled startup script"
            }
            Some(_) if !self.startup.is_empty() => "Manage startup · No other mappers detected",
            Some(_) => "No other mappers detected",
        };
        Row::new(
            "Startup and conflicts",
            detail,
            Op::Request(Request::Status),
        )
    }

    pub(super) fn show_diagnostics(&mut self) {
        // Another controller may have changed setup since we opened Settings.
        // Rebuild the parent and restore focus by operation, not by old index.
        self.panels.clear();
        self.settings();
        if let Some(index) = self
            .rows()
            .iter()
            .position(|row| matches!(row.op, Op::Request(Request::Status)))
        {
            self.select(index);
        }
        let mut rows: Vec<_> = self
            .startup
            .iter()
            .map(|action| {
                let title = match action.change {
                    Change::Disable => "Disable at startup",
                    Change::Restore => "Restore at startup",
                    Change::DisableMapper => "Disable Magic Mapper at startup",
                };
                Row::new(title, &action.filename, Op::Info)
            })
            .collect();
        rows.push(Row::new("Check again", "", Op::Request(Request::Status)));
        let hint = match self.diagnostics {
            None => "Could not check other mappers. Try again.",
            Some(d)
                if !d.detected() && self.startup.iter().any(|a| a.change == Change::Restore) =>
            {
                "A script is backed up. Restore it to switch back."
            }
            Some(d) if !d.detected() => "No other mappers detected.",
            Some(d) => {
                append_findings(&mut rows, d);
                "Review each script before changing it. Restart the TV after switching mappers."
            }
        };
        let mut panel = Panel::new("Settings", "Startup and conflicts", hint, rows);
        panel.startup = self.startup.clone();
        self.panels.push(panel);
    }
}

fn append_findings(rows: &mut Vec<Row>, d: Report) {
    if d.python_startup || d.python_running {
        let (title, action) = match (d.python_startup, d.python_running) {
            (true, true) => (
                "Python Magic Mapper · Running and at startup",
                "Back up your mappings. Stop the Python mapper and disable its startup script before switching.",
            ),
            (true, false) => (
                "Python Magic Mapper · Startup script",
                "Back up your mappings and disable the Python startup script before switching.",
            ),
            _ => (
                "Python Magic Mapper · Running",
                "Stop the Python mapper or fully restart the TV.",
            ),
        };
        rows.push(Row::new(title, action, Op::Info));
    }
    if d.input_hook_startup || d.input_hook_marker {
        let (title, action) = if d.input_hook_startup {
            (
                "LG Input Hook · Startup script",
                "Disable LG Input Hook or uninstall it, then fully restart the TV.",
            )
        } else {
            (
                "LG Input Hook · Session marker",
                "The marker can outlast the app. Fully restart the TV, then check again.",
            )
        };
        rows.push(Row::new(title, action, Op::Info));
    }
    if d.luma_startup {
        rows.push(Row::new(
            "Luma · Startup script",
            "Stop the mapper in Luma’s Remote settings. On older builds, turn off Open Luma with.",
            Op::Info,
        ));
    }
    if d.unknown_startup {
        rows.push(Row::new(
            "Unrecognized startup script",
            "Review the mapper scripts in init.d. Leave unfamiliar files in place.",
            Op::Info,
        ));
    }
}

#[test]
fn checking_again_replaces_findings_and_never_treats_an_unavailable_scan_as_clear() {
    let mut m = Model::new();
    let mut d = Report {
        python_running: true,
        python_startup: true,
        input_hook_marker: true,
        luma_startup: true,
        unknown_startup: true,
        ..Report::default()
    };
    let update = |m: &mut Model, report: Option<Report>, installed: bool| {
        let request = m.next.take().unwrap();
        assert!(matches!(request, Request::Status));
        m.complete(
            request,
            Ok(json!({"status":{"installed":installed,"config":{}},"mapperDiagnostics":report})),
        );
    };
    update(&mut m, Some(d), false);
    assert!(m.mapper_warning().is_some());
    m.select(0);
    m.activate();
    m.select(0);
    m.activate();
    update(&mut m, Some(d), false);
    assert_eq!(m.rows().len(), 5);
    assert!(m.rows()[1].title.contains("Running and at startup"));
    assert!(m.rows()[2].title.contains("Session marker"));
    assert!(m.rows()[3].title.contains("Luma"));
    assert!(m.rows()[4].title.contains("Unrecognized"));
    m.activate();
    update(&mut m, None, true);
    assert_eq!(m.rows().len(), 1);
    assert!(m.panels.last().unwrap().hint.contains("Could not check"));
    m.activate();
    d = Report::default();
    update(&mut m, Some(d), true);
    assert_eq!(m.panels.len(), 2);
    assert!(m.mapper_warning().is_none());
    m.activate();
    let request = m.next.take().unwrap();
    m.complete(request, Err("Controller unavailable".into()));
    assert!(m.panels.last().unwrap().hint.contains("Could not check"));
    assert!(m.mapper_warning().unwrap().contains("unavailable"));
    m.back();
    assert!(m.rows()[m.selection()].detail.contains("unavailable"));
    assert_eq!(m.rows()[m.selection()].title, "Startup and conflicts");
    assert!(m.next.is_none());
}
