use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
};

use chrono::{Datelike, Local, NaiveDate};
use rxing::BarcodeFormat;
use shared::{
    parse_gs1_barcode_data, parse_gs1_expiration_date, parse_gs1_receipt_data, Gs1BarcodeData,
    Gs1ReceiptData, Gs1ReceiptKind, StockReceiptRequest,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};

use crate::{
    api,
    barcode::{
        je_gs1_standard_za_prijem, klasifikuj_barkod, naziv_formata, tekst_za_dijagnostiku,
        DecodedBarcode,
    },
    Date, OgilenkoWindow, PrijemSken, SkenLog,
};

fn je_ean_format(format: BarcodeFormat) -> bool {
    matches!(format, BarcodeFormat::EAN_8 | BarcodeFormat::EAN_13)
}

pub fn inicijalizuj_log_model(ui: &OgilenkoWindow) {
    let prodaja_model = Rc::new(VecModel::<SkenLog>::default());
    ui.set_prodaja_logovi(ModelRc::from(prodaja_model));

    let prijem_model = Rc::new(VecModel::<PrijemSken>::default());
    ui.set_prijem_skenovi(ModelRc::from(prijem_model));

    let danas = Local::now().date_naive();
    ui.set_prijem_date(slint_date(danas));
}

pub fn dodaj_log_prodaje(ui: &OgilenkoWindow, tekst: String) {
    let vreme = Local::now().format("%H:%M:%S").to_string();
    let model_rc = ui.get_prodaja_logovi();

    if let Some(vec_model) = model_rc.as_any().downcast_ref::<VecModel<SkenLog>>() {
        vec_model.insert(
            0,
            SkenLog {
                vreme: vreme.into(),
                tekst: tekst.into(),
            },
        );
        if vec_model.row_count() > 50 {
            vec_model.remove(50);
        }
    }
}

pub fn obradi_skenirani_barkod(
    ui: &OgilenkoWindow,
    sken: DecodedBarcode,
    ocr_aktivan: &AtomicBool,
    sesija: &AtomicU32,
) {
    let barkod = sken.text.trim().to_string();
    if barkod.is_empty() {
        return;
    }
    let klasifikacija = klasifikuj_barkod(sken.format, &sken.text);
    let gs1_standard = je_gs1_standard_za_prijem(sken.format, klasifikacija);
    let dijagnostika = format!(
        "Format: {} | Očitana vrednost: {}",
        naziv_formata(sken.format),
        tekst_za_dijagnostiku(&sken.text)
    );

    if ui.get_aktivni_tab() != 1 {
        dodaj_log_prodaje(ui, format!("{} | {}", klasifikacija.name, dijagnostika));
        std::thread::spawn(move || {
            if let Err(error) = api::posalji_sken_prodaje(barkod) {
                log::warn!("Slanje prodajnog barkoda nije uspelo: {error}");
            }
        });
        return;
    }

    ui.set_prijem_dijagnostika(dijagnostika.clone().into());
    if ui.get_prijem_barkod().as_str() == barkod {
        return;
    }

    let ean = je_ean_format(sken.format);
    sesija.fetch_add(1, Ordering::AcqRel);
    ui.set_prijem_modal_otvoren(false);
    ui.set_prijem_barkod(barkod.clone().into());
    ui.set_prijem_tip_barkoda(klasifikacija.name.into());
    ui.set_prijem_tip_smernice(klasifikacija.guidance.into());
    ui.set_prijem_tip_potvrda("".into());
    ui.set_prijem_tip_potvrdjen(false);
    ui.set_prijem_paket(false);
    let gs1_fields = match sken.format {
        BarcodeFormat::CODE_128 | BarcodeFormat::DATA_MATRIX | BarcodeFormat::QR_CODE => {
            parse_gs1_barcode_data(&barkod)
        }
        _ => None,
    };
    let gs1_data = match sken.format {
        BarcodeFormat::CODE_128 | BarcodeFormat::DATA_MATRIX | BarcodeFormat::QR_CODE => {
            parse_gs1_receipt_data(&barkod)
        }
        _ => None,
    };
    ui.set_prijem_gs1_u_podacima(gs1_data.is_some());
    ui.set_prijem_gs1_standarda(gs1_standard);
    ui.set_prijem_ean(ean);

    let expiration_date = if ean {
        None
    } else {
        gs1_fields
            .as_ref()
            .and_then(|data| data.expiration_date)
            .or_else(|| parse_gs1_expiration_date(&barkod))
    };
    dodaj_prijem_sken(
        ui,
        klasifikacija.name,
        &barkod,
        sken.format,
        gs1_fields.as_ref(),
        expiration_date,
    );

    if let Some(gs1) = &gs1_fields {
        ui.set_prijem_gtin(gs1.gtin.clone().unwrap_or_default().into());
        ui.set_prijem_kolicina(
            gs1.quantity
                .map(|quantity| quantity.to_string())
                .unwrap_or_else(|| "1".to_string())
                .into(),
        );
        ui.set_prijem_serija(gs1.batch_number.clone().unwrap_or_default().into());
    } else if matches!(sken.format, BarcodeFormat::EAN_13 | BarcodeFormat::EAN_8) {
        ui.set_prijem_gtin(barkod.clone().into());
        ui.set_prijem_kolicina("1".into());
        ui.set_prijem_serija("".into());
    } else {
        ui.set_prijem_gtin("".into());
        ui.set_prijem_kolicina("1".into());
        ui.set_prijem_serija("".into());
    }

    if ean {
        ui.set_prijem_rok("".into());
        ui.set_prijem_rok_u_barkodu(false);
        ocr_aktivan.store(false, Ordering::Release);
        ui.set_prijem_status(
            "EAN sken je prikazan informativno; EAN ne sadrži količinu, LOT ni rok.".into(),
        );
        ui.set_prijem_modal_naslov(format!("EAN — {}", klasifikacija.name).into());
        ui.set_prijem_modal_detalji(
            format!(
                "Format: {}\n\nKod: {}\n\nGTIN: {}\n\nKoličina: nije sadržana u EAN-u\n\nLOT: nije sadržan u EAN-u\n\nRok: nije sadržan u EAN-u",
                naziv_formata(sken.format),
                tekst_za_dijagnostiku(&barkod),
                barkod
            )
            .into(),
        );
        ui.set_prijem_modal_otvoren(true);
        return;
    }

    if let Some(gs1) = gs1_fields.as_ref() {
        if gs1.kind == Gs1ReceiptKind::Package {
            ui.set_prijem_paket(true);
            ocr_aktivan.store(false, Ordering::Release);
            if let Some(datum) = expiration_date {
                ui.set_prijem_rok_u_barkodu(true);
                postavi_prijem_datum(ui, datum);
            } else {
                ui.set_prijem_rok_u_barkodu(false);
                ui.set_prijem_rok("".into());
            }
            if let Some(complete_gs1) = gs1_data.as_ref() {
                obradi_gs1_paket(ui, complete_gs1);
            } else {
                ui.set_prijem_status(
                    "Prepoznat je GS1 paket, ali nedostaju obavezni podaci za prijem. Paket se trenutno prikazuje samo informativno.".into(),
                );
            }
            return;
        }
    }

    if let Some(datum) = expiration_date {
        ui.set_prijem_rok_u_barkodu(true);
        ocr_aktivan.store(false, Ordering::Release);
        postavi_prijem_datum(ui, datum);
        ui.set_prijem_status(if gs1_fields.is_some() {
            "GS1 podaci su očitani; rok trajanja je pronađen u barkodu.".into()
        } else {
            "Rok trajanja je pročitan iz GS1 barkoda.".into()
        });
    } else {
        ui.set_prijem_rok_u_barkodu(false);
        ui.set_prijem_rok("".into());
        ocr_aktivan.store(true, Ordering::Release);
        ui.set_prijem_status(if gs1_fields.is_some() {
            "GS1 podaci su očitani. OCR pokušava da pročita rok; ako ne uspe, izaberite datum kalendarom.".into()
        } else {
            "Barkod nema prepoznat GS1 rok. OCR pokušava da ga pročita; ako ne uspe ili datum nije odštampan, izaberite datum kalendarom.".into()
        });
    }
}

fn dodaj_prijem_sken(
    ui: &OgilenkoWindow,
    tip: &str,
    barkod: &str,
    format: BarcodeFormat,
    gs1_data: Option<&Gs1BarcodeData>,
    rok: Option<NaiveDate>,
) {
    let model_rc = ui.get_prijem_skenovi();
    let Some(model) = model_rc.as_any().downcast_ref::<VecModel<PrijemSken>>() else {
        return;
    };

    let mut detalji = vec![
        format!("Prepoznati tip: {tip}"),
        format!("Format dekodera: {}", naziv_formata(format)),
        format!("Očitani sadržaj: {}", tekst_za_dijagnostiku(barkod)),
    ];

    if let Some(gs1) = gs1_data {
        detalji.push(match &gs1.gtin {
            Some(gtin) => format!("GTIN (AI 01/02): {gtin}"),
            None => "GTIN (AI 01/02): nije očitan".into(),
        });
        detalji.push(match gs1.quantity {
            Some(quantity) => format!("Količina (AI 30/37): {quantity}"),
            None => "Količina (AI 30/37): nije navedena; unesite je ručno".into(),
        });
        detalji.push(match &gs1.batch_number {
            Some(batch) => format!("Lot (AI 10): {batch}"),
            None => "Lot (AI 10): nije naveden u barkodu".into(),
        });
        if gs1.kind == Gs1ReceiptKind::Package {
            detalji.push("Vrsta: paket/omotno pakovanje; prijem paketa još nije podržan.".into());
        }
    } else if matches!(format, BarcodeFormat::EAN_13 | BarcodeFormat::EAN_8) {
        detalji.push(format!("GTIN: {barkod}"));
        detalji.push(
            "Ovaj stariji EAN sadrži identifikator artikla, ali ne i količinu, lot ili rok.".into(),
        );
        detalji.push(
            "EAN se prikazuje informativno; ručna forma je namenjena ne-EAN kodovima.".into(),
        );
    } else if tip.starts_with("GS1") {
        detalji.push(
            "GS1 sadržaj je prepoznat, ali nijedno podržano AI polje nije dekodirano.".into(),
        );
        detalji.push("Proverite očitani sadržaj pre prijema.".into());
    } else {
        detalji.push("Nisu prepoznata potpuna GS1 polja za automatski prijem.".into());
        detalji.push("Proverite barkod; količinu unesite ručno ako nije očitana.".into());
    }

    match rok {
        Some(datum) => detalji.push(format!(
            "Rok trajanja (AI 17): {}",
            datum.format("%Y-%m-%d")
        )),
        None => {
            if matches!(format, BarcodeFormat::EAN_13 | BarcodeFormat::EAN_8) {
                detalji.push("Rok trajanja nije sadržan u EAN-u.".into());
            } else {
                detalji.push("Rok trajanja (AI 17) nije pronađen u barkodu.".into());
                detalji.push("OCR pokušava da pročita datum sa ambalaže; ako ne uspe ili datum ne postoji, izaberite ga kalendarom.".into());
            }
        }
    }

    let vreme = Local::now().format("%H:%M:%S").to_string();
    model.insert(
        0,
        PrijemSken {
            vreme: vreme.into(),
            tip: tip.into(),
            detalji: detalji.join("\n\n").into(),
        },
    );
    if model.row_count() > 25 {
        model.remove(25);
    }
}

fn obradi_gs1_paket(ui: &OgilenkoWindow, gs1: &Gs1ReceiptData) {
    ui.set_prijem_status(
        format!(
            "Prepoznat je paket sa GTIN-om {} i količinom {}. Prijem paketa još nije podržan.",
            gs1.gtin, gs1.quantity
        )
        .into(),
    );
    // TODO: Dodati poseban tok prijema paketa i mapiranje AI 02 / AI 37 kada backend to podrži.
}

pub fn povezi_prijem_callback(
    ui: &OgilenkoWindow,
    ocr_aktivan: Arc<AtomicBool>,
    sesija: Arc<AtomicU32>,
) {
    let ui_weak_prijem: Weak<OgilenkoWindow> = ui.as_weak();
    let ui_weak_tip = ui.as_weak();
    let ui_weak_kalendar = ui_weak_prijem.clone();
    let ocr_za_kalendar = Arc::clone(&ocr_aktivan);
    let sesija_za_kalendar = Arc::clone(&sesija);

    ui.on_potvrdi_prijem_tip(move |potvrdjeno| {
        let Some(u) = ui_weak_tip.upgrade() else {
            return;
        };
        u.set_prijem_tip_potvrdjen(potvrdjeno);
        u.set_prijem_tip_potvrda(if potvrdjeno {
            "Potvrđeno: predloženi tip odgovara barkodu.".into()
        } else {
            "Označeno kao pogrešno. Nemojte slati prijem; proverite barkod i ponovo skenirajte."
                .into()
        });
    });

    ui.on_rok_izabran(move |year, month, day| {
        let Some(u) = ui_weak_kalendar.upgrade() else {
            return;
        };
        let Some(datum) = NaiveDate::from_ymd_opt(year, month as u32, day as u32) else {
            u.set_prijem_status("Greška: izabrani datum nije ispravan.".into());
            return;
        };

        sesija_za_kalendar.fetch_add(1, Ordering::AcqRel);
        ocr_za_kalendar.store(false, Ordering::Release);
        postavi_prijem_datum(&u, datum);
        u.set_prijem_status("Datum roka izabran u kalendaru.".into());
    });

    ui.on_posalji_prijem(move |barkod, kolicina, rok, serija| {
        let Some(u) = ui_weak_prijem.upgrade() else {
            return;
        };

        sesija.fetch_add(1, Ordering::AcqRel);
        ocr_aktivan.store(false, Ordering::Release);

        // 1. Validacija barkoda
        let barcode = barkod.trim().to_string();
        if barcode.is_empty() {
            u.set_prijem_status("Greška: Unesite ili skenirajte barkod.".into());
            return;
        }

        // 2. Parsiranje količine u `u64`
        let quantity: u64 = match kolicina.trim().parse() {
            Ok(q) if q > 0 => q,
            _ => {
                u.set_prijem_status("Greška: Količina mora biti pozitivan broj.".into());
                return;
            }
        };

        // 3. Parsiranje roka trajanja (`YYYY-MM-DD`)
        let rok_str = rok.trim();
        let expiration_date = if rok_str.is_empty() {
            parse_gs1_expiration_date(&barcode)
        } else {
            NaiveDate::parse_from_str(rok_str, "%Y-%m-%d").ok()
        };
        let Some(expiration_date) = expiration_date else {
            u.set_prijem_status("Rok nije prepoznat. Izaberite datum roka u kalendaru.".into());
            return;
        };

        // 4. Opcioni broj serije
        let serija_str = serija.trim();
        let batch_number = if serija_str.is_empty() {
            None
        } else {
            Some(serija_str.to_string())
        };

        let zahtev = StockReceiptRequest {
            barcode,
            quantity,
            expiration_date: Some(expiration_date),
            batch_number,
        };

        u.set_prijem_status("Šaljem na server...".into());
        let ui_copy = ui_weak_prijem.clone();

        std::thread::spawn(move || {
            let rezultat = api::posalji_prijem_robe(zahtev);

            let _ = slint::invoke_from_event_loop(move || {
                if let Some(u) = ui_copy.upgrade() {
                    match rezultat {
                        Ok(res) => {
                            u.set_prijem_status(
                                format!(
                                    "Uspešno: {} (novo stanje: {})",
                                    res.article_name, res.total_quantity
                                )
                                .into(),
                            );
                            u.set_prijem_barkod("".into());
                            u.set_prijem_dijagnostika("".into());
                            u.set_prijem_gs1_u_podacima(false);
                            u.set_prijem_gs1_standarda(false);
                            u.set_prijem_ean(false);
                            u.set_prijem_gtin("".into());
                            u.set_prijem_tip_barkoda("".into());
                            u.set_prijem_tip_smernice("".into());
                            u.set_prijem_tip_potvrda("".into());
                            u.set_prijem_tip_potvrdjen(false);
                            u.set_prijem_paket(false);
                            u.set_prijem_kolicina("1".into());
                            u.set_prijem_rok("".into());
                            u.set_prijem_rok_u_barkodu(false);
                            u.set_prijem_serija("".into());
                        }
                        Err(err) => {
                            u.set_prijem_status(format!("Greška: {}", err).into());
                        }
                    }
                }
            });
        });
    });
}

pub fn postavi_ocr_rok(ui: &OgilenkoWindow, datum: NaiveDate) {
    postavi_prijem_datum(ui, datum);
    ui.set_prijem_status("Rok trajanja je prepoznat OCR-om. Proverite datum pre čuvanja.".into());
}

pub fn prijavi_ocr_gresku(ui: &OgilenkoWindow) {
    ui.set_prijem_status("OCR nije dostupan. Izaberite datum roka trajanja kalendarom.".into());
}

fn postavi_prijem_datum(ui: &OgilenkoWindow, datum: NaiveDate) {
    ui.set_prijem_rok(datum.format("%Y-%m-%d").to_string().into());
    ui.set_prijem_date(slint_date(datum));
}

fn slint_date(datum: NaiveDate) -> Date {
    Date {
        day: datum.day() as i32,
        month: datum.month() as i32,
        year: datum.year(),
    }
}

#[cfg(test)]
mod tests {
    use super::je_ean_format;
    use rxing::BarcodeFormat;
    use shared::parse_gs1_barcode_data;

    const GS1_128_TEST_CODES: [&str; 3] = [
        "]C101012345678901281727123110LOT2026\u{1d}3012",
        "]C1010123456789012810LOT42\u{1d}3012",
        "]C101012345678901281726123110LOTNOQTY",
    ];

    #[test]
    fn samo_ean_8_i_ean_13_su_informativni_bez_rucne_forme() {
        assert!(je_ean_format(BarcodeFormat::EAN_8));
        assert!(je_ean_format(BarcodeFormat::EAN_13));
        assert!(!je_ean_format(BarcodeFormat::CODE_128));
        assert!(!je_ean_format(BarcodeFormat::DATA_MATRIX));
    }

    #[test]
    fn gs1_128_uzorci_sadrze_podatke_za_parsiranje() {
        for barkod in GS1_128_TEST_CODES {
            assert!(barkod.starts_with("]C1"));
            assert!(parse_gs1_barcode_data(barkod).is_some());
        }
    }
}
