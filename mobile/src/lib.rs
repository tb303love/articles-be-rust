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
    ui_logic::inicijalizuj_log_model(&ui);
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
    std::thread::spawn(move || {
        if camera_permission::sacekaj_dozvolu_za_kameru(&app_for_camera) {
            camera::pokreni_ndk_kameru(
                ui_weak_cam,
                zvucni_signal,
                &app_for_camera,
                ocr_aktivan_za_kameru,
                ocr_sesija_za_kameru,
            );
        }
    });

    ui.run().unwrap();
}
