use super::*;
use crate::diagnostics::Report;

impl Model {
    pub fn mapper_warning(&self) -> Option<&'static str> {
        if self.launcher || self.status.is_null() {
            return None;
        }
        match self.diagnostics {
            Some(d) if d.detected() => {
                Some("Check for other mappers in Settings · Startup or session activity detected")
            }
            None => Some("Mapper check unavailable · Try again in Settings"),
            _ => None,
        }
    }

    pub(super) fn diagnostics_row(&self) -> Row {
        let detail = match self.diagnostics {
            None => "Check unavailable. Try again.",
            Some(d) if d.detected() => "Review startup and session details",
            Some(_) => "No other mappers detected",
        };
        Row::new(
            "Check for other mappers",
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
        let mut rows = vec![Row::new("Check again", "", Op::Request(Request::Status))];
        let hint = match self.diagnostics {
            None => "Could not check other mappers. Try again.",
            Some(d) if !d.detected() => "No other mappers detected.",
            Some(d) => {
                append_findings(&mut rows, d);
                "This check leaves apps and startup scripts unchanged. Standby does not end a session."
            }
        };
        self.panels
            .push(Panel::new("Settings", "Other mappers", hint, rows));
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
    m.select(2);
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
    assert_eq!(m.rows()[m.selection()].title, "Check for other mappers");
    assert!(m.next.is_none());
}
