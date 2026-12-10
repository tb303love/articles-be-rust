use jni_legacy::{
    objects::{GlobalRef, JValue},
    JavaVM,
};

pub struct BeepSignal {
    vm: JavaVM,
    tone_generator: GlobalRef,
}

impl BeepSignal {
    pub fn new() -> jni_legacy::errors::Result<Self> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast())? };
        let tone_generator = {
            let mut env = vm.attach_current_thread()?;
            let tone_generator = env.new_object(
                "android/media/ToneGenerator",
                "(II)V",
                &[JValue::Int(3), JValue::Int(100)],
            )?;
            env.new_global_ref(tone_generator)?
        };

        Ok(Self { vm, tone_generator })
    }

    pub fn beep(&self) {
        let result = self.vm.attach_current_thread().and_then(|mut env| {
            env.call_method(
                &self.tone_generator,
                "startTone",
                "(II)Z",
                &[JValue::Int(24), JValue::Int(120)],
            )?
            .z()
        });

        match result {
            Ok(true) => {}
            Ok(false) => log::warn!("Android nije mogao da pokrene zvučni signal skenera"),
            Err(error) => log::warn!("Ne mogu da pustim zvučni signal skenera: {error}"),
        }
    }
}

impl Drop for BeepSignal {
    fn drop(&mut self) {
        match self.vm.attach_current_thread() {
            Ok(mut env) => {
                if let Err(error) = env.call_method(&self.tone_generator, "release", "()V", &[]) {
                    log::warn!("Ne mogu da oslobodim Android generator zvuka: {error}");
                }
            }
            Err(error) => log::warn!("Ne mogu da se povežem sa Android JVM radi oslobađanja zvuka: {error}"),
        }
    }
}
