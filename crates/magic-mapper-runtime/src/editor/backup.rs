use super::*;

impl Model {
    fn backup_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if self.launcher {
            rows.push(Row::new("Cancel", "", Op::Back));
        }
        rows.push(Row::new(
            "Export mappings",
            "Overwrite the backup with the current mappings.",
            Op::Request(Request::Export),
        ));
        rows.push(Row::new(
            "Import mappings",
            "Replace all mappings from the backup. Keep TV settings.",
            Op::Request(Request::Import(
                text(&self.status["configDigest"]).to_owned(),
            )),
        ));
        rows
    }

    pub(super) fn backup(&mut self) {
        self.panels.push(Panel::new(
            "Settings",
            "Mapping backup",
            "Use mappings.json in the mapper's data folder. This file may contain private webhook URLs. Restore only a file you trust.",
            self.backup_rows(),
        ));
    }

    pub(super) fn refresh_backup(&mut self) {
        let rows = self.backup_rows();
        if let Some(panel) = self.panels.last_mut() {
            panel.rows = rows;
        }
    }

    pub(super) fn backup_complete(&mut self, request: &Request, reply: &Value) {
        let result = match request {
            Request::Export => "Saved mappings.json",
            _ if reply["stale"] == true => "Mappings changed. Review them before importing.",
            _ => "Mappings imported",
        };
        // A stale import requires reviewing the new mappings before retrying.
        if self.launcher || reply["stale"] == true {
            self.panels.clear();
            self.toast = result.into();
        } else {
            self.refresh_backup();
            if let Some(panel) = self.panels.last_mut() {
                let row = &mut panel.rows[panel.focus];
                row.title.push_str(" · ");
                row.title.push_str(result);
            }
        }
    }

    pub(super) fn home_assistant(&mut self) {
        self.editor("curl", None);
        // A preset starts fresh. Never forward another webhook's headers or body.
        self.inputs = json!({"method":"POST","url":"http://homeassistant.local:8123/api/webhook/"});
        let panel = self.panels.last_mut().unwrap();
        panel.title = "Home Assistant".into();
        panel.hint = "Add your webhook ID to the URL. Adjust the server address if needed. The TV stores the URL in plain text.".into();
        self.refresh_fields();
    }
}
