//! Dozvola za kameru u toku rada (Android 6+). Manifest je samo deklariše,
//! a korisnik mora i da je odobri - pozivamo metode Activity-ja preko JNI-ja.

use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};
use winit::platform::android::activity::AndroidApp;

const KAMERA: &str = "android.permission.CAMERA";
/// `PackageManager.PERMISSION_GRANTED`
const ODOBRENA: i32 = 0;

pub fn ima_dozvolu_kamere(app: &AndroidApp) -> bool {
    pozovi(app, |env, activity, dozvola| {
        let rezultat = env
            .call_method(activity, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(dozvola)])?
            .i()?;
        Ok(rezultat == ODOBRENA)
    })
    .unwrap_or(false)
}

/// Otvara sistemski prozor za dozvolu. Odgovor ne stiže ovde (NativeActivity nema
/// `onRequestPermissionsResult`), pa UI posle proverava `ima_dozvolu_kamere`.
pub fn trazi_dozvolu_kamere(app: &AndroidApp) {
    pozovi(app, |env, activity, dozvola| {
        let niz = env.new_object_array(1, "java/lang/String", dozvola)?;
        env.call_method(
            activity,
            "requestPermissions",
            "([Ljava/lang/String;I)V",
            &[JValue::Object(&niz), JValue::Int(1)],
        )?;
        Ok(())
    });
}

/// Poziva `f` sa Activity-jem i stringom dozvole. Lokalne JNI reference se oslobađaju
/// na kraju poziva - nit je trajno zakačena za JVM, pa bi se inače gomilale.
fn pozovi<T>(
    app: &AndroidApp,
    f: impl FnOnce(&mut JNIEnv, &JObject, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    let rezultat = (|| {
        // SAFETY: android-activity daje ispravan `JavaVM*` koji živi koliko i proces
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let mut env = vm.attach_current_thread()?;
        // SAFETY: globalna referenca na Activity koju drži android-activity dok aplikacija
        // radi. `JObject` je ne briše pri odbacivanju, pa je ne brišemo ni mi.
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let rezultat = env.with_local_frame(4, |env| {
            let dozvola = env.new_string(KAMERA)?;
            f(env, &activity, &dozvola)
        });
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        rezultat
    })();

    rezultat.map_err(|e| log::error!("JNI poziv za dozvolu kamere: {e}")).ok()
}
