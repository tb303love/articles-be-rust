mod api;
mod barcode;
#[cfg(target_os = "android")]
mod camera;
#[cfg(target_os = "android")]
mod camera_permission;
#[cfg(target_os = "android")]
mod expiration_ocr;
mod scan_throttle;
#[cfg(target_os = "android")]
mod sound;
mod ui_logic;

use slint::ComponentHandle;
#[cfg(target_os = "android")]
use std::sync::{
    atomic::{AtomicBool, AtomicU32},
    Arc,
};

slint::include_modules!();

#[cfg(target_os = "android")]
fn postavi_status_dozvole_kamere(
    ui_weak: slint::Weak<OgilenkoWindow>,
    status: &'static str,
    ceka: bool,
) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_camera_permission_status(status.into());
            ui.set_camera_permission_waiting(ceka);
        }
    });
}

#[cfg(target_os = "android")]
fn pokreni_tok_dozvole_kamere(
    app: slint::android::AndroidApp,
    ui_weak: slint::Weak<OgilenkoWindow>,
    zvucni_signal: Option<Arc<sound::BeepSignal>>,
    ocr_aktivan: Arc<AtomicBool>,
    ocr_sesija: Arc<AtomicU32>,
    zahtev_u_toku: Arc<AtomicBool>,
) {
    if zahtev_u_toku.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }

    postavi_status_dozvole_kamere(ui_weak.clone(), "Čekam odgovor za dozvolu kamere…", true);

    std::thread::spawn(move || {
        if camera_permission::sacekaj_dozvolu_za_kameru(&app) {
            postavi_status_dozvole_kamere(ui_weak.clone(), "", false);
            camera::pokreni_ndk_kameru(ui_weak, zvucni_signal, &app, ocr_aktivan, ocr_sesija);
        } else {
            postavi_status_dozvole_kamere(
                ui_weak,
                "Pristup kameri nije potvrđen. Odobri dozvolu da bi skeniranje radilo; ako se sistemski upit više ne prikazuje, uključi dozvolu u podešavanjima aplikacije.",
                false,
            );
        }

        zahtev_u_toku.store(false, std::sync::atomic::Ordering::Release);
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );

    let app_for_camera = app.clone();
    slint::android::init(app).unwrap();

    let ui = OgilenkoWindow::new().unwrap();
    let ocr_aktivan = Arc::new(AtomicBool::new(false));
    let ocr_sesija = Arc::new(AtomicU32::new(0));

    // 1. Inicijalizacija modela i UI callback-ova
    ui_logic::inicijalizuj_prijem_model(&ui);
    ui_logic::povezi_prijem_callback(&ui, Arc::clone(&ocr_aktivan), Arc::clone(&ocr_sesija));

    // 2. Pokretanje kamere u pozadinskoj niti
    let ui_weak_cam = ui.as_weak();
    let zvucni_signal = match sound::BeepSignal::new() {
        Ok(signal) => Some(Arc::new(signal)),
        Err(error) => {
            log::warn!("Zvučna potvrda nije dostupna: {error}");
            None
        }
    };
    let ocr_aktivan_za_kameru = Arc::clone(&ocr_aktivan);
    let ocr_sesija_za_kameru = Arc::clone(&ocr_sesija);
    let zahtev_u_toku = Arc::new(AtomicBool::new(false));
    let app_za_ponovni_pokusaj = app_for_camera.clone();
    let ui_weak_za_ponovni_pokusaj = ui.as_weak();
    let zvucni_signal_za_ponovni_pokusaj = zvucni_signal.clone();
    let ocr_aktivan_za_ponovni_pokusaj = Arc::clone(&ocr_aktivan);
    let ocr_sesija_za_ponovni_pokusaj = Arc::clone(&ocr_sesija);
    let zahtev_u_toku_za_ponovni_pokusaj = Arc::clone(&zahtev_u_toku);
    ui.on_ponovi_dozvolu_za_kameru(move || {
        pokreni_tok_dozvole_kamere(
            app_za_ponovni_pokusaj.clone(),
            ui_weak_za_ponovni_pokusaj.clone(),
            zvucni_signal_za_ponovni_pokusaj.clone(),
            Arc::clone(&ocr_aktivan_za_ponovni_pokusaj),
            Arc::clone(&ocr_sesija_za_ponovni_pokusaj),
            Arc::clone(&zahtev_u_toku_za_ponovni_pokusaj),
        );
    });
    pokreni_tok_dozvole_kamere(
        app_for_camera,
        ui_weak_cam,
        zvucni_signal,
        ocr_aktivan_za_kameru,
        ocr_sesija_za_kameru,
        zahtev_u_toku,
    );

    ui.run().unwrap();
}
