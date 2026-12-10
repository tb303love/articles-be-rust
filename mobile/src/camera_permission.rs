use std::{
    thread,
    time::{Duration, Instant},
};

use jni::{
    objects::{JObject, JObjectArray, JString, JValue},
    refs::Global,
    vm::JavaVM,
};
use slint::android::AndroidApp;

const CAMERA_PERMISSION: &str = "android.permission.CAMERA";
const CAMERA_PERMISSION_REQUEST_CODE: i32 = 1;
const CAMERA_PERMISSION_WAIT_TIMEOUT: Duration = Duration::from_secs(30);

pub fn sacekaj_dozvolu_za_kameru(app: &AndroidApp) -> bool {
    match ima_dozvolu_za_kameru(app) {
        Ok(true) => return true,
        Ok(false) => {}
        Err(error) => {
            log::error!("Ne mogu da proverim CAMERA dozvolu: {error}");
            return false;
        }
    }

    let moze_da_prepozna_odbacivanje = match treba_prikazati_objasnjenje_dozvole(app) {
        Ok(prikazi) => !prikazi,
        Err(error) => {
            log::warn!("Ne mogu da proverim prethodni status CAMERA dozvole: {error}");
            false
        }
    };

    let app_za_zahtev = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        match ima_dozvolu_za_kameru(&app_za_zahtev) {
            Ok(true) => {}
            Ok(false) => {
                if let Err(error) = zatrazi_dozvolu_za_kameru(&app_za_zahtev) {
                    log::error!("Ne mogu da zatražim CAMERA dozvolu: {error}");
                }
            }
            Err(error) => log::error!("Ne mogu da proverim CAMERA dozvolu: {error}"),
        }
    }));

    let deadline = Instant::now() + CAMERA_PERMISSION_WAIT_TIMEOUT;
    loop {
        match ima_dozvolu_za_kameru(app) {
            Ok(true) => return true,
            Ok(false) => {
                if moze_da_prepozna_odbacivanje {
                    match treba_prikazati_objasnjenje_dozvole(app) {
                        Ok(true) => {
                            log::info!("Korisnik nije odobrio CAMERA dozvolu");
                            return false;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            log::warn!("Ne mogu da proverim status CAMERA dozvole: {error}");
                        }
                    }
                }

                if Instant::now() >= deadline {
                    log::warn!("Isteklo je čekanje na CAMERA dozvolu");
                    return false;
                }

                thread::sleep(Duration::from_millis(250));
            }
            Err(error) => {
                log::error!("Ne mogu da proverim CAMERA dozvolu: {error}");
                return false;
            }
        }
    }
}

fn treba_prikazati_objasnjenje_dozvole(app: &AndroidApp) -> jni::errors::Result<bool> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity_ptr)? };
        let permission = env.new_string(CAMERA_PERMISSION)?;
        let permission_object = JObject::from(permission);
        env.call_method(
            activity.as_ref(),
            jni::jni_str!("shouldShowRequestPermissionRationale"),
            jni::jni_sig!("(Ljava/lang/String;)Z"),
            &[JValue::Object(&permission_object)],
        )?
        .z()
    })
}

fn ima_dozvolu_za_kameru(app: &AndroidApp) -> jni::errors::Result<bool> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity_ptr)? };
        let permission = env.new_string(CAMERA_PERMISSION)?;
        let permission_object = JObject::from(permission);
        let granted = env
            .call_method(
                activity.as_ref(),
                jni::jni_str!("checkSelfPermission"),
                jni::jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission_object)],
            )?
            .i()?;

        Ok(granted == 0)
    })
}

fn zatrazi_dozvolu_za_kameru(app: &AndroidApp) -> jni::errors::Result<()> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity_ptr)? };
        let permission = env.new_string(CAMERA_PERMISSION)?;
        let permissions = JObjectArray::<JString>::new(env, 1, &permission)?;

        env.call_method(
            activity.as_ref(),
            jni::jni_str!("requestPermissions"),
            jni::jni_sig!("([Ljava/lang/String;I)V"),
            &[
                JValue::Object(permissions.as_ref()),
                JValue::Int(CAMERA_PERMISSION_REQUEST_CODE),
            ],
        )?;
        Ok(())
    })
}
