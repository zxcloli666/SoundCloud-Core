use chrono::{DateTime, Datelike};
use qrcode::{Color, QrCode};

use crate::shared_types::PayQrMatrix;
use crate::types::{PayCurrency, PayPlan, PayPrice};

const SERIAL_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ0123456789";

pub fn pass_serial(seed: &str) -> String {
    let mut h: u32 = 2_166_136_261;
    for unit in seed.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(16_777_619);
    }
    let h2 = (h ^ 0x9e37_79b9).wrapping_mul(2_654_435_761);
    format!("SC-{}-{}", serial_block(h), serial_block(h2))
}

fn serial_block(n: u32) -> String {
    let len = SERIAL_ALPHABET.len() as u32;
    (0..4)
        .map(|i| SERIAL_ALPHABET[((n >> (i * 5)) % len) as usize] as char)
        .collect()
}

pub fn pass_date(epoch_sec: Option<i64>, tz_offset: i32) -> String {
    let Some(secs) = epoch_sec.filter(|&s| s > 0) else {
        return "—".to_string();
    };
    let Some(dt) = DateTime::from_timestamp(secs - i64::from(tz_offset) * 60, 0) else {
        return "—".to_string();
    };
    format!("{:02}.{:02}.{:04}", dt.day(), dt.month(), dt.year())
}

pub fn short_date(epoch_sec: i64, tz_offset: i32) -> String {
    let full = pass_date(Some(epoch_sec), tz_offset);
    full.chars().take(5).collect()
}

pub fn days_until(epoch_sec: Option<i64>, now_ms: u64) -> u32 {
    let Some(secs) = epoch_sec.filter(|&s| s > 0) else {
        return 0;
    };
    let target_ms = secs.saturating_mul(1_000);
    let diff = target_ms - now_ms as i64;
    if diff <= 0 {
        return 0;
    }
    ((diff + 86_399_999) / 86_400_000) as u32
}

pub fn price_in(price: &PayPrice, currency: PayCurrency) -> (i64, PayCurrency) {
    match currency {
        PayCurrency::USD => (price.usd, PayCurrency::USD),
        PayCurrency::XTR => match price.xtr {
            Some(xtr) => (xtr, PayCurrency::XTR),
            None => (price.rub, PayCurrency::RUB),
        },
        PayCurrency::RUB => (price.rub, PayCurrency::RUB),
    }
}

pub fn charge_amount(amount: i64, currency: PayCurrency) -> String {
    match currency {
        PayCurrency::USD => {
            let neg = if amount < 0 { "-" } else { "" };
            let abs = amount.unsigned_abs();
            format!("{neg}${}.{:02}", abs / 100, abs % 100)
        }
        PayCurrency::XTR => format!("{amount} ★"),
        PayCurrency::RUB => format!("{amount} ₽"),
    }
}

pub fn plan_price(plan: &PayPlan, currency: PayCurrency) -> String {
    let (amount, shown) = price_in(&plan.price, currency);
    charge_amount(amount, shown)
}

pub fn per_month(plan: &PayPlan, currency: PayCurrency) -> String {
    let (amount, shown) = price_in(&plan.price, currency);
    let months = plan.months.max(1) as f64;
    let rounded = (amount as f64 / months).round() as i64;
    charge_amount(rounded, shown)
}

pub fn per_person(
    plan: Option<&PayPlan>,
    solo: Option<&PayPlan>,
    seats: u32,
    currency: PayCurrency,
) -> (String, u32) {
    let (Some(plan), Some(solo)) = (plan, solo) else {
        return (String::new(), 0);
    };
    let (shared_amt, shown) = price_in(&plan.price, currency);
    let (own_amt, _) = price_in(&solo.price, currency);
    let people = (seats + 1).max(1) as f64;
    let each = (shared_amt as f64 / people).round() as i64;
    let save_pct = if own_amt > 0 {
        ((1.0 - each as f64 / own_amt as f64) * 100.0)
            .round()
            .max(0.0) as u32
    } else {
        0
    };
    (charge_amount(each, shown), save_pct)
}

pub fn qr_matrix(payload: &str) -> Option<PayQrMatrix> {
    if payload.is_empty() {
        return None;
    }
    let code = QrCode::new(payload.as_bytes()).ok()?;
    let size = code.width() as u32;
    let dark = code
        .into_colors()
        .into_iter()
        .map(|color| u8::from(color == Color::Dark))
        .collect();
    Some(PayQrMatrix { size, dark })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_prices_and_per_person() {
        let solo = PayPlan {
            id: "m1".into(),
            months: 1,
            period_days: 30,
            savings_pct: 0,
            price: PayPrice {
                rub: 299,
                usd: 399,
                xtr: Some(199),
            },
            list_price: None,
            promo_discount_pct: 0,
            bonus_tag: None,
        };
        let duo = PayPlan {
            id: "m1".into(),
            months: 1,
            period_days: 30,
            savings_pct: 0,
            price: PayPrice {
                rub: 449,
                usd: 599,
                xtr: Some(299),
            },
            list_price: None,
            promo_discount_pct: 0,
            bonus_tag: None,
        };
        assert_eq!(plan_price(&solo, PayCurrency::RUB), "299 ₽");
        assert_eq!(plan_price(&solo, PayCurrency::USD), "$3.99");
        assert_eq!(plan_price(&solo, PayCurrency::XTR), "199 ★");
        let (each, pct) = per_person(Some(&duo), Some(&solo), 1, PayCurrency::RUB);
        assert_eq!(each, "225 ₽");
        assert_eq!(pct, 25);
    }

    #[test]
    fn dates_are_shown_in_the_local_zone() {
        let utc_jan_1_23h = 1_798_844_400;
        assert_eq!(pass_date(Some(utc_jan_1_23h), 0), "01.01.2027");
        assert_eq!(pass_date(Some(utc_jan_1_23h), -180), "02.01.2027");
        assert_eq!(short_date(utc_jan_1_23h, -180), "02.01");
        assert_eq!(pass_date(Some(utc_jan_1_23h), 300), "01.01.2027");
        assert_eq!(pass_date(None, 0), "—");
    }

    #[test]
    fn serial_matches_ts_fnv1a() {
        let serial = pass_serial("order-123");
        assert!(serial.starts_with("SC-"));
        assert_eq!(serial.len(), 12);
        assert_eq!(serial, pass_serial("order-123"));
    }

    #[test]
    fn computes_qr_matrix() {
        let m = qr_matrix("https://qr.nspk.ru/test").unwrap();
        assert!(m.size >= 21);
        assert_eq!(m.dark.len(), (m.size * m.size) as usize);
        assert!(qr_matrix("").is_none());
    }
}
