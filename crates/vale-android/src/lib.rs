//! The library that the Android app loads. `GameActivity` calls
//! `android_main`, and the Java class `dev.vale.app.MainActivity` calls the
//! `Java_` functions.

#[cfg(target_os = "android")]
mod android {
    use std::ffi::c_void;

    use vale_app::android::AndroidApp;

    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        vale_app::android::run(app);
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeSetInsets(
        _env: *mut c_void,
        _this: *mut c_void,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    ) {
        vale_app::android::set_insets(left, top, right, bottom);
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeSetKeyboard(
        _env: *mut c_void,
        _this: *mut c_void,
        height: i32,
    ) {
        vale_app::android::set_keyboard(height);
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeBack(
        _env: *mut c_void,
        _this: *mut c_void,
    ) {
        vale_app::android::press_back();
    }
}
