use chrono::NaiveDate;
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
        assert_eq!(serde_json::from_value::<StockReceiptRequest>(poslato).unwrap(), prijem);
    }

    #[test]
    fn odgovor_na_prijem_putuje_kao_camel_case_json() {
        let odgovor = StockReceiptResponse { article_name: "Mleko 1L".into(), total_quantity: 40 };
        let poslato = serde_json::to_value(&odgovor).unwrap();
        assert_eq!(poslato, json!({ "articleName": "Mleko 1L", "totalQuantity": 40 }));
        assert_eq!(serde_json::from_value::<StockReceiptResponse>(poslato).unwrap(), odgovor);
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
}
