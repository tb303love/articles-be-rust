use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

/// Jedan sken sa telefona - telefon ga šalje, server ga prima (`POST /api/scans/sales`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarcodeRequest {
    pub barcode: String,
}

/// Prijem robe sa telefona: nova serija za artikal sa datim barkodom (red u `article_stock`).
/// Imena polja su ista kao u `ArticleStockInputDto` na serveru.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockReceiptRequest {
    pub barcode: String,
    pub quantity: u64,
    /// `None` = roba bez roka trajanja
    pub expiration_date: Option<NaiveDate>,
    /// `None` = serija nije upisana
    pub batch_number: Option<String>,
}
/// Odgovor servera na prijem robe - telefon ga samo prikaže
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockReceiptResponse {
    pub article_name: String,
    /// Ukupna zaliha artikla posle ovog prijema (sve serije)
    pub total_quantity: u64,
}

/// Podaci za prijem koji su kompletno pročitani iz GS1 barkoda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gs1ReceiptData {
    pub gtin: String,
    pub quantity: u64,
    pub batch_number: String,
    pub expiration_date: Option<NaiveDate>,
    pub kind: Gs1ReceiptKind,
}

/// Polja koja su prepoznata u GS1 barkodu, uključujući nepotpune prijemne podatke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gs1BarcodeData {
    pub gtin: Option<String>,
    pub quantity: Option<u64>,
    pub batch_number: Option<String>,
    pub expiration_date: Option<NaiveDate>,
    pub kind: Gs1ReceiptKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gs1ReceiptKind {
    TradeItem,
    Package,
}

/// Parsira GS1 GTIN, količinu, lot i opcioni rok iz GS1-128 ili GS1 2D sadržaja.
/// Za običan artikal traži lot; paket prepoznaje preko AI 02 i količine iz AI 37.
pub fn parse_gs1_receipt_data(barcode: &str) -> Option<Gs1ReceiptData> {
    let data = parse_gs1_barcode_data(barcode)?;
    let quantity = data.quantity?;
    let batch_number = match data.kind {
        Gs1ReceiptKind::TradeItem => data.batch_number?,
        Gs1ReceiptKind::Package => data.batch_number.unwrap_or_default(),
    };

    Some(Gs1ReceiptData {
        gtin: data.gtin?,
        quantity,
        batch_number,
        expiration_date: data.expiration_date,
        kind: data.kind,
    })
}

/// Parsira GS1 Application Identifier vrednosti koje su prisutne, bez uslova da je payload potpun.
pub fn parse_gs1_barcode_data(barcode: &str) -> Option<Gs1BarcodeData> {
    let mut data = barcode.trim();
    if ["]C1", "]d2", "]Q3"]
        .iter()
        .any(|identifier| data.starts_with(identifier))
    {
        data = data.get(3..)?;
    }
    if data.is_empty() || !data.is_ascii() {
        return None;
    }

    let mut parsed = ParsedGs1ReceiptData::default();
    if data.starts_with('(') {
        parse_parenthesized_gs1(data, &mut parsed)?;
    } else {
        parse_raw_gs1(data, &mut parsed)?;
    }

    let kind = if parsed.contained_gtin.is_some() {
        Gs1ReceiptKind::Package
    } else {
        Gs1ReceiptKind::TradeItem
    };
    let quantity = match kind {
        Gs1ReceiptKind::TradeItem => parsed.quantity_30.or(parsed.quantity_37),
        Gs1ReceiptKind::Package => parsed.quantity_37,
    };
    let gtin = match kind {
        Gs1ReceiptKind::TradeItem => parsed.gtin,
        Gs1ReceiptKind::Package => parsed.contained_gtin,
    };

    if gtin.is_none()
        && quantity.is_none()
        && parsed.batch_number.is_none()
        && parsed.expiration_date.is_none()
    {
        return None;
    }

    Some(Gs1BarcodeData {
        gtin,
        quantity,
        batch_number: parsed.batch_number,
        expiration_date: parsed.expiration_date,
        kind,
    })
}

/// Heuristički prepoznaje GS1 sadržaj za prikaz testne klasifikacije.
pub fn is_gs1_element_string(barcode: &str) -> bool {
    let mut data = barcode.trim();
    let has_symbology_identifier = ["]C1", "]d2", "]Q3"]
        .iter()
        .any(|identifier| data.starts_with(identifier));
    if has_symbology_identifier {
        return true;
    }
    if !data.is_ascii() {
        return false;
    }

    if ["(00)", "(01)", "(02)", "(10)", "(17)", "(30)", "(37)"]
        .iter()
        .any(|ai| data.starts_with(ai))
    {
        return true;
    }

    if data.starts_with("01") || data.starts_with("02") {
        data = match data.get(2..) {
            Some(data) => data,
            None => return false,
        };
        if valid_gtin_14(data.get(..14).unwrap_or_default()) {
            return true;
        }
    }

    parse_gs1_receipt_data(barcode).is_some() || parse_gs1_expiration_date(barcode).is_some()
}

#[derive(Default)]
struct ParsedGs1ReceiptData {
    gtin: Option<String>,
    contained_gtin: Option<String>,
    quantity_30: Option<u64>,
    quantity_37: Option<u64>,
    batch_number: Option<String>,
    expiration_date: Option<NaiveDate>,
}

fn parse_parenthesized_gs1(data: &str, parsed: &mut ParsedGs1ReceiptData) -> Option<()> {
    let mut index = 0;
    while index < data.len() {
        let remaining = data.get(index..)?;
        let content = remaining.strip_prefix('(')?;
        let ai_end = content.find(')')?;
        let ai = &content[..ai_end];
        let value_start = index + ai_end + 2;
        let after_ai = data.get(value_start..)?;
        let value_length = after_ai.find('(').unwrap_or(after_ai.len());
        let value = after_ai.get(..value_length)?;
        apply_gs1_receipt_ai(ai, value, parsed)?;
        index = value_start + value_length;
    }
    Some(())
}

fn parse_raw_gs1(data: &str, parsed: &mut ParsedGs1ReceiptData) -> Option<()> {
    let mut index = 0;
    while index < data.len() {
        if data.as_bytes()[index] == 0x1d {
            index += 1;
            continue;
        }

        let remaining = data.get(index..)?;
        if let Some(value_length) = gs1_measurement_ai_length(remaining) {
            let ai = remaining.get(..4)?;
            let value = remaining.get(4..4 + value_length)?;
            apply_gs1_receipt_ai(ai, value, parsed)?;
            index += 4 + value_length;
            continue;
        }

        if let Some(ai_length) = gs1_variable_ai_length(remaining) {
            let ai = remaining.get(..ai_length)?;
            let value_start = remaining.get(ai_length..)?;
            let (value, separator_length) = match value_start.find('\u{1d}') {
                Some(separator) => (value_start.get(..separator)?, separator + 1),
                None => (value_start, value_start.len()),
            };
            apply_gs1_receipt_ai(ai, value, parsed)?;
            index += ai_length + separator_length;
            continue;
        }

        let value_length = gs1_fixed_ai_length(remaining)?;
        let ai = remaining.get(..2)?;
        let value = remaining.get(2..2 + value_length)?;
        apply_gs1_receipt_ai(ai, value, parsed)?;
        index += 2 + value_length;
    }
    Some(())
}

fn gs1_variable_ai_length(data: &str) -> Option<usize> {
    if matches!(data.get(..2), Some("10" | "21" | "30" | "37")) {
        Some(2)
    } else if matches!(data.get(..3), Some("390" | "392" | "393")) {
        Some(3)
    } else {
        None
    }
}

fn apply_gs1_receipt_ai(ai: &str, value: &str, parsed: &mut ParsedGs1ReceiptData) -> Option<()> {
    match ai {
        "01" => {
            if !valid_gtin_14(value) {
                return None;
            }
            parsed.gtin = Some(value.to_string());
        }
        "02" => {
            if !valid_gtin_14(value) {
                return None;
            }
            parsed.contained_gtin = Some(value.to_string());
        }
        "10" => {
            if value.is_empty() || value.len() > 20 {
                return None;
            }
            parsed.batch_number = Some(value.to_string());
        }
        "17" => parsed.expiration_date = Some(parse_gs1_date(value)?),
        "30" | "37" => {
            if value.is_empty()
                || value.len() > 8
                || !value.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            let quantity = value.parse::<u64>().ok().filter(|quantity| *quantity > 0)?;
            if ai == "30" {
                parsed.quantity_30 = Some(quantity);
            } else {
                parsed.quantity_37 = Some(quantity);
            }
        }
        _ => {}
    }
    Some(())
}

fn valid_gtin_14(gtin: &str) -> bool {
    if gtin.len() != 14 || !gtin.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }

    let sum: u32 = gtin
        .bytes()
        .rev()
        .skip(1)
        .enumerate()
        .map(|(index, digit)| u32::from(digit - b'0') * if index % 2 == 0 { 3 } else { 1 })
        .sum();
    let check_digit = gtin.as_bytes()[13] - b'0';
    (10 - sum % 10) % 10 == u32::from(check_digit)
}

/// Extracts GS1 Application Identifier 17 (expiration date) from a decoded barcode.
pub fn parse_gs1_expiration_date(barcode: &str) -> Option<NaiveDate> {
    let mut data = barcode.trim();
    let has_symbology_identifier = ["]C1", "]d2", "]Q3"]
        .iter()
        .any(|identifier| data.starts_with(identifier));
    if has_symbology_identifier {
        data = &data[3..];
    }
    if !data.is_ascii() {
        return None;
    }

    if let Some(index) = data.find("(17)") {
        return parse_gs1_date(data.get(index + 4..index + 10)?);
    }

    let mut index = 0;
    let mut saw_gs1_context = has_symbology_identifier;
    let bytes = data.as_bytes();

    while index < bytes.len() {
        if bytes[index] == 0x1d {
            saw_gs1_context = true;
            index += 1;
            continue;
        }

        let remaining = &data[index..];
        if remaining.starts_with("17") {
            if saw_gs1_context {
                return parse_gs1_date(remaining.get(2..8)?);
            }
            return None;
        }

        if let Some(length) = gs1_fixed_ai_length(remaining) {
            saw_gs1_context = true;
            index += remaining[..2].len() + length;
            if index > bytes.len() {
                return None;
            }
            continue;
        }

        if gs1_variable_ai(remaining) {
            saw_gs1_context = true;
            let Some(separator) = remaining.find('\u{1d}') else {
                return None;
            };
            index += separator + 1;
            continue;
        }

        if let Some(length) = gs1_measurement_ai_length(remaining) {
            saw_gs1_context = true;
            index += 4 + length;
            if index > bytes.len() {
                return None;
            }
            continue;
        }

        return None;
    }

    None
}

fn gs1_fixed_ai_length(data: &str) -> Option<usize> {
    let ai = data.get(..2)?;
    match ai {
        "00" => Some(18),
        "01" | "02" => Some(14),
        "11" | "12" | "13" | "15" | "16" | "17" => Some(6),
        "20" => Some(2),
        _ => None,
    }
}

fn gs1_variable_ai(data: &str) -> bool {
    matches!(data.get(..2), Some("10" | "21" | "30" | "37"))
        || matches!(data.get(..3), Some("390" | "392" | "393"))
}

fn gs1_measurement_ai_length(data: &str) -> Option<usize> {
    let ai = data.get(..4)?;
    let prefix = ai.get(..3)?;
    let value = ai.get(3..)?.as_bytes().first()?.is_ascii_digit();
    let prefix = prefix.parse::<u16>().ok()?;
    let supported_prefix = (310..=316).contains(&prefix)
        || (320..=337).contains(&prefix)
        || (340..=357).contains(&prefix)
        || (360..=369).contains(&prefix);
    (value && supported_prefix).then_some(6)
}

fn parse_gs1_date(value: &str) -> Option<NaiveDate> {
    if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let year = value.get(..2)?.parse::<i32>().ok()?;
    let year = if year < 50 { 2000 + year } else { 1900 + year };
    let month = value.get(2..4)?.parse::<u32>().ok()?;
    let day = value.get(4..)?.parse::<u32>().ok()?;
    let first_of_month = NaiveDate::from_ymd_opt(year, month, 1)?;

    if day == 0 {
        first_of_month
            .checked_add_months(Months::new(1))?
            .pred_opt()
    } else {
        NaiveDate::from_ymd_opt(year, month, day)
    }
}

/// Extract an explicitly labelled expiration date from OCR text.
pub fn parse_expiration_date_from_text(text: &str) -> Option<NaiveDate> {
    let uppercase = text.to_ascii_uppercase();
    let markers = [
        "BEST BEFORE",
        "UPOTREBLJIVO DO",
        "EXPIRY",
        "USE BY",
        "ROK",
        "EXP",
        "BB",
    ];

    for marker in markers {
        for (index, _) in uppercase.match_indices(marker) {
            let before_is_boundary =
                index == 0 || !uppercase.as_bytes()[index - 1].is_ascii_alphanumeric();
            let end = index + marker.len();
            let after_is_boundary =
                end == uppercase.len() || !uppercase.as_bytes()[end].is_ascii_alphanumeric();
            if !before_is_boundary || !after_is_boundary {
                continue;
            }

            let text_after_marker = &uppercase[end..];
            for candidate in text_after_marker.split(|character: char| {
                !character.is_ascii_digit() && !matches!(character, '.' | '/' | '-')
            }) {
                if let Some(date) = parse_ocr_date(candidate) {
                    return Some(date);
                }
            }
        }
    }

    None
}

fn parse_ocr_date(value: &str) -> Option<NaiveDate> {
    let value = value.trim_matches(['.', '/', '-']);
    for format in [
        "%Y-%m-%d", "%Y/%m/%d", "%Y.%m.%d", "%d-%m-%Y", "%d/%m/%Y", "%d.%m.%Y", "%d-%m-%y",
        "%d/%m/%y", "%d.%m.%y",
    ] {
        if let Ok(date) = NaiveDate::parse_from_str(value, format) {
            return Some(date);
        }
    }

    for format in ["%m-%Y", "%m/%Y", "%m.%Y"] {
        if let Ok(date) = NaiveDate::parse_from_str(&format!("01{value}"), &format!("%d{format}")) {
            let next_month = date.checked_add_months(Months::new(1))?;
            return next_month.pred_opt();
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prijem_putuje_kao_camel_case_json_sa_iso_datumom() {
        let prijem = StockReceiptRequest {
            barcode: "86042192".into(),
            quantity: 12,
            expiration_date: NaiveDate::from_ymd_opt(2027, 3, 15),
            batch_number: Some("L2304A".into()),
        };
        let poslato = serde_json::to_value(&prijem).unwrap();
        assert_eq!(
            poslato,
            json!({
                "barcode": "86042192",
                "quantity": 12,
                "expirationDate": "2027-03-15",
                "batchNumber": "L2304A",
            })
        );
        assert_eq!(
            serde_json::from_value::<StockReceiptRequest>(poslato).unwrap(),
            prijem
        );
    }

    #[test]
    fn odgovor_na_prijem_putuje_kao_camel_case_json() {
        let odgovor = StockReceiptResponse {
            article_name: "Mleko 1L".into(),
            total_quantity: 40,
        };
        let poslato = serde_json::to_value(&odgovor).unwrap();
        assert_eq!(
            poslato,
            json!({ "articleName": "Mleko 1L", "totalQuantity": 40 })
        );
        assert_eq!(
            serde_json::from_value::<StockReceiptResponse>(poslato).unwrap(),
            odgovor
        );
    }

    #[test]
    fn prijem_bez_roka_i_serije() {
        let primljeno: StockReceiptRequest = serde_json::from_value(json!({
            "barcode": "86042192",
            "quantity": 1,
            "expirationDate": null,
        }))
        .unwrap();
        assert_eq!(primljeno.expiration_date, None);
        assert_eq!(primljeno.batch_number, None);
    }

    #[test]
    fn parsira_gs1_rok_isteka_iz_ai_17() {
        let barcode = "01012345678901281727031510LOT-9";
        assert_eq!(
            parse_gs1_expiration_date(barcode),
            NaiveDate::from_ymd_opt(2027, 3, 15)
        );
        assert_eq!(
            parse_gs1_expiration_date("]d2010123456789012817270315"),
            NaiveDate::from_ymd_opt(2027, 3, 15)
        );
        assert_eq!(
            parse_gs1_expiration_date("010123456789012810LOT-9\u{1d}17270315"),
            NaiveDate::from_ymd_opt(2027, 3, 15)
        );
        assert_eq!(
            parse_gs1_expiration_date("(01)01234567890128(17)270315"),
            NaiveDate::from_ymd_opt(2027, 3, 15)
        );
    }

    #[test]
    fn parsira_potpune_gs1_podatke_iz_code128_i_data_matrix_sadrzaja() {
        let expected = Gs1ReceiptData {
            gtin: "01234567890128".into(),
            quantity: 12,
            batch_number: "LOT-9".into(),
            expiration_date: NaiveDate::from_ymd_opt(2027, 3, 15),
            kind: Gs1ReceiptKind::TradeItem,
        };

        assert_eq!(
            parse_gs1_receipt_data("]C101012345678901281727031510LOT-9\u{1d}3012"),
            Some(expected.clone())
        );
        assert_eq!(
            parse_gs1_receipt_data("]d20101234567890128172703153012\u{1d}10LOT-9"),
            Some(expected)
        );
        assert_eq!(
            parse_gs1_receipt_data("(01)01234567890128(17)270315(10)LOT-9(37)12"),
            Some(Gs1ReceiptData {
                gtin: "01234567890128".into(),
                quantity: 12,
                batch_number: "LOT-9".into(),
                expiration_date: NaiveDate::from_ymd_opt(2027, 3, 15),
                kind: Gs1ReceiptKind::TradeItem,
            })
        );
        assert_eq!(
            parse_gs1_receipt_data("(02)01234567890128(37)12(10)LOT-9"),
            Some(Gs1ReceiptData {
                gtin: "01234567890128".into(),
                quantity: 12,
                batch_number: "LOT-9".into(),
                expiration_date: None,
                kind: Gs1ReceiptKind::Package,
            })
        );
        assert_eq!(
            parse_gs1_receipt_data("(02)01234567890128(37)12"),
            Some(Gs1ReceiptData {
                gtin: "01234567890128".into(),
                quantity: 12,
                batch_number: String::new(),
                expiration_date: None,
                kind: Gs1ReceiptKind::Package,
            })
        );
    }

    #[test]
    fn gs1_info_mode_requires_valid_product_quantity_and_lot() {
        assert_eq!(parse_gs1_receipt_data("4006381333931"), None);
        assert_eq!(parse_gs1_receipt_data("01012345678901283012"), None);
        assert_eq!(parse_gs1_receipt_data("010123456789012810LOT-9"), None);
        assert_eq!(
            parse_gs1_receipt_data("0101234567890128300\u{1d}10LOT-9"),
            None
        );
        assert_eq!(
            parse_gs1_receipt_data("010123456789012810LOT-9\u{1d}3012"),
            Some(Gs1ReceiptData {
                gtin: "01234567890128".into(),
                quantity: 12,
                batch_number: "LOT-9".into(),
                expiration_date: None,
                kind: Gs1ReceiptKind::TradeItem,
            })
        );
    }

    #[test]
    fn parsira_delimicna_gs1_polja_bez_izmisljanja_nedostajucih_podataka() {
        assert_eq!(
            parse_gs1_barcode_data("01012345678901283012"),
            Some(Gs1BarcodeData {
                gtin: Some("01234567890128".into()),
                quantity: Some(12),
                batch_number: None,
                expiration_date: None,
                kind: Gs1ReceiptKind::TradeItem,
            })
        );
        assert_eq!(parse_gs1_receipt_data("01012345678901283012"), None);
    }

    #[test]
    fn prepoznaje_gs1_sadrzaj_i_ne_mesa_ga_sa_obicnim_ean() {
        assert!(is_gs1_element_string("]C10101234567890128"));
        assert!(is_gs1_element_string("(01)01234567890128"));
        assert!(is_gs1_element_string("0101234567890128"));
        assert!(!is_gs1_element_string("4006381333931"));
    }

    #[test]
    fn parsira_ui_gs1_128_testne_primere() {
        assert_eq!(
            parse_gs1_barcode_data("]C101012345678901281727123110LOT2026\u{1d}3012"),
            Some(Gs1BarcodeData {
                gtin: Some("01234567890128".into()),
                quantity: Some(12),
                batch_number: Some("LOT2026".into()),
                expiration_date: NaiveDate::from_ymd_opt(2027, 12, 31),
                kind: Gs1ReceiptKind::TradeItem,
            })
        );
        assert_eq!(
            parse_gs1_barcode_data("]C1010123456789012810LOT42\u{1d}3012"),
            Some(Gs1BarcodeData {
                gtin: Some("01234567890128".into()),
                quantity: Some(12),
                batch_number: Some("LOT42".into()),
                expiration_date: None,
                kind: Gs1ReceiptKind::TradeItem,
            })
        );
        assert_eq!(
            parse_gs1_barcode_data("]C101012345678901281726123110LOTNOQTY"),
            Some(Gs1BarcodeData {
                gtin: Some("01234567890128".into()),
                quantity: None,
                batch_number: Some("LOTNOQTY".into()),
                expiration_date: NaiveDate::from_ymd_opt(2026, 12, 31),
                kind: Gs1ReceiptKind::TradeItem,
            })
        );
    }

    #[test]
    fn gs1_dan_00_znaci_poslednji_dan_meseca_i_ean_se_ne_tumaci_kao_ai() {
        assert_eq!(
            parse_gs1_expiration_date("011234567890123417240200"),
            NaiveDate::from_ymd_opt(2024, 2, 29)
        );
        assert_eq!(parse_gs1_expiration_date("1760000000000"), None);
        assert_eq!(parse_gs1_expiration_date("010123456789012817991332"), None);
    }

    #[test]
    fn ocr_date_requires_expiration_label_and_supports_month_year() {
        assert_eq!(
            parse_expiration_date_from_text("EXP 12/2027"),
            NaiveDate::from_ymd_opt(2027, 12, 31)
        );
        assert_eq!(
            parse_expiration_date_from_text("BEST BEFORE: 15.03.2027"),
            NaiveDate::from_ymd_opt(2027, 3, 15)
        );
        assert_eq!(parse_expiration_date_from_text("LOT 12/2027"), None);
    }
}
