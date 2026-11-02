//! Ogilenko skener - Android aplikacija u čistom Rust-u.
//!
//! Ulaz je `android_main`, koji poziva ugrađena Android `NativeActivity`
//! (bez ijedne linije Jave/Kotlina i bez Gradle-a). Na Windowsu se kompajliraju samo
//! moduli koji ne zavise od Androida (obrada kadra i dekoder), da bi se testirali
//! sa `cargo test -p mobile`.

// Na Windowsu ove module koriste samo testovi
#![cfg_attr(not(target_os = "android"), allow(dead_code))]
// `unsafe` je dozvoljen samo u modulima koji to izričito traže (FFI), i svaki blok mora
// imati `// SAFETY:` objašnjenje
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod datum;
mod dekoder;
mod slika;

#[cfg(target_os = "android")]
mod app;
/// NDK Camera2 - jedino mesto sa `unsafe` za kameru
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod camera2;
/// JNI pozivi za dozvolu kamere
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod dozvola;
#[cfg(target_os = "android")]
mod kamera;
#[cfg(target_os = "android")]
mod prijem;

#[cfg(target_os = "android")]
#[allow(unsafe_code)] // `no_mangle` - ulaznu tačku traži android-activity po imenu
#[no_mangle]
fn android_main(android_app: winit::platform::android::activity::AndroidApp) {
    // Logovi se čitaju sa: adb logcat -s ogilenko
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("ogilenko"),
    );
    log::info!("Ogilenko skener pokrenut");

    let options = eframe::NativeOptions {
        android_app: Some(android_app.clone()),
        ..Default::default()
    };

    if let Err(e) = eframe::run_native(
        "Ogilenko skener",
        options,
        Box::new(|_cc| Ok(Box::new(app::SkenerApp::new(android_app)))),
    ) {
        log::error!("Aplikacija se zaustavila sa greškom: {e}");
    }
}
