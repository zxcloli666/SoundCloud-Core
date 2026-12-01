use bytes::Bytes;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Raw {
    pub body: Bytes,
    pub headers: Vec<(String, String)>,
}

impl Raw {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}
