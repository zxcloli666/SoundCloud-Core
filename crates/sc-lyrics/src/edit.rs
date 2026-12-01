use crate::lyrics::Lyrics;

impl Lyrics {
    pub fn set_offset(&self, urn: &str, seconds: f64) {
        self.0.offsets.update(|offsets| offsets.set(urn, seconds));
        let mut state = self.state();
        self.publish(&mut state, urn);
        drop(state);
        self.wake();
    }

    pub async fn flush(&self) -> Result<(), sc_store::Error> {
        self.0.offsets.flush().await?;
        self.0.own.flush().await
    }

    pub fn edit_text(&self, urn: &str) -> String {
        self.state()
            .slots
            .get(urn)
            .and_then(|slot| slot.content.as_ref())
            .map(|content| content.edit_text())
            .unwrap_or_default()
    }
}
