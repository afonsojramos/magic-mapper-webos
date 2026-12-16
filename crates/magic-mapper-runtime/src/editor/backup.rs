use super::*;

impl Model {
    pub(super) fn backup(&mut self) {
        self.panels.push(Panel::new(
            "Settings",
            "Mapping backup",
            "Use mappings.json in the mapper's data folder. This file may contain private webhook URLs. Restore only a file you trust.",
            vec![
                Row::new("Cancel", "", Op::Back),
                Row::new("Export mappings", "Overwrite the backup with the current mappings.", Op::Request(Request::Export)),
                Row::new("Import mappings", "Replace all mappings from the backup. Keep TV settings.", Op::Request(Request::Import(text(&self.status["configDigest"]).to_owned()))),
            ],
        ));
    }

    pub(super) fn backup_complete(&mut self, request: &Request, reply: &Value) {
        self.panels.clear();
        self.toast = match request {
            Request::Export => "Saved mappings.json",
            _ if reply["stale"] == true => "Mappings changed. Review them before importing.",
            _ => "Mappings imported",
        }
        .into();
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
