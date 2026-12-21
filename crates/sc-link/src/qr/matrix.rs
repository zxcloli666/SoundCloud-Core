use qrcode::{Color, EcLevel, QrCode};
use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct QrMatrix {
    pub size: u32,
    pub dark: String,
}

pub(crate) fn matrix_of(payload: &str) -> Option<QrMatrix> {
    let code = QrCode::with_error_correction_level(payload, EcLevel::M).ok()?;
    let dark = code
        .to_colors()
        .into_iter()
        .map(|color| if color == Color::Dark { '1' } else { '0' })
        .collect();
    Some(QrMatrix {
        size: code.width() as u32,
        dark,
    })
}

pub(crate) fn payload_of(token: &str, mode: super::QrMode) -> String {
    let mode = match mode {
        super::QrMode::Pull => "pull",
        super::QrMode::Push => "push",
    };
    format!("scd://link?token={token}&mode={mode}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr::QrMode;

    #[test]
    fn the_grid_is_square_with_finder_corners() {
        let payload = payload_of("abcdefghijklmnopqrstuvwx", QrMode::Push);
        assert_eq!(
            payload,
            "scd://link?token=abcdefghijklmnopqrstuvwx&mode=push"
        );
        let matrix = matrix_of(&payload).unwrap();
        let size = matrix.size as usize;
        assert_eq!(matrix.dark.len(), size * size);
        assert!(size >= 21 && (size - 21).is_multiple_of(4));
        let at = |row: usize, col: usize| matrix.dark.as_bytes()[row * size + col];
        for (row, col) in [(0, 0), (0, size - 1), (size - 1, 0)] {
            assert_eq!(at(row, col), b'1');
        }
        assert_eq!(at(1, 1), b'0');
        assert_eq!(at(3, 3), b'1');
    }

    #[test]
    fn the_same_text_gives_the_same_grid() {
        let a = matrix_of("scd://link?token=x&mode=pull");
        assert_eq!(a, matrix_of("scd://link?token=x&mode=pull"));
        assert_ne!(a, matrix_of("scd://link?token=y&mode=pull"));
    }
}
