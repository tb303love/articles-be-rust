use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc::Receiver,
    Arc,
};

use chrono::NaiveDate;
use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use rten::Model;
use slint::Weak;

use crate::{ui_logic, OgilenkoWindow};

const DETECTION_MODEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/text-detection.rten"));
const RECOGNITION_MODEL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/text-recognition.rten"));

pub type OcrFrame = (Vec<u8>, u32, u32, u32);

pub fn pokreni_ocr_radnika(
    receiver: Receiver<OcrFrame>,
    ui_weak: Weak<OgilenkoWindow>,
    ocr_aktivan: Arc<AtomicBool>,
    sesija: Arc<AtomicU32>,
) {
    std::thread::spawn(move || {
        let mut engine = None;

        for (luma, width, height, frame_session) in receiver {
            if !ocr_aktivan.load(Ordering::Acquire)
                || sesija.load(Ordering::Relaxed) != frame_session
            {
                continue;
            }

            if engine.is_none() {
                match napravi_ocr_engine() {
                    Ok(ocr_engine) => engine = Some(ocr_engine),
                    Err(error) => {
                        log::error!("Ne mogu da pokrenem OCR za rok trajanja: {error}");
                        ocr_aktivan.store(false, Ordering::Release);
                        let ui_za_gresku = ui_weak.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui_za_gresku.upgrade() {
                                ui_logic::prijavi_ocr_gresku(&ui);
                            }
                        });
                        return;
                    }
                }
            }

            let Some(datum) = engine
                .as_ref()
                .and_then(|ocr_engine| ocr_engine.ocitaj_rok(&luma, width, height))
            else {
                continue;
            };

            if sesija.load(Ordering::Relaxed) != frame_session {
                continue;
            }
            if ocr_aktivan
                .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                continue;
            }
            if sesija.load(Ordering::Relaxed) != frame_session {
                ocr_aktivan.store(true, Ordering::Release);
                continue;
            }

            let ui_za_datum = ui_weak.clone();
            let sesija_za_datum = Arc::clone(&sesija);
            let _ = slint::invoke_from_event_loop(move || {
                if sesija_za_datum.load(Ordering::Relaxed) == frame_session {
                    if let Some(ui) = ui_za_datum.upgrade() {
                        ui_logic::postavi_ocr_rok(&ui, datum);
                    }
                }
            });
        }
    });
}

struct RokOcr {
    engine: OcrEngine,
}

impl RokOcr {
    fn ocitaj_rok(&self, luma: &[u8], width: u32, height: u32) -> Option<NaiveDate> {
        let rgb: Vec<u8> = luma.iter().flat_map(|pixel| [*pixel; 3]).collect();
        let source = ImageSource::from_bytes(&rgb, (width, height)).ok()?;
        let input = self.engine.prepare_input(source).ok()?;
        let text = self.engine.get_text(&input).ok()?;
        shared::parse_expiration_date_from_text(&text)
    }
}

fn napravi_ocr_engine() -> Result<RokOcr, String> {
    let detection_model =
        Model::load(DETECTION_MODEL.to_vec()).map_err(|error| error.to_string())?;
    let recognition_model =
        Model::load(RECOGNITION_MODEL.to_vec()).map_err(|error| error.to_string())?;
    let engine = OcrEngine::new(OcrEngineParams {
        detection_model: Some(detection_model),
        recognition_model: Some(recognition_model),
        ..Default::default()
    })
    .map_err(|error| error.to_string())?;

    Ok(RokOcr { engine })
}
