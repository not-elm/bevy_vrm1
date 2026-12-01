pub type AppResult<T = ()> = Result<T, anyhow::Error>;

macro_rules! vrm_error {
    // NOTE: This arm must stay above `$err:expr`, which would otherwise take a
    // lone literal and log its `{name}` placeholders verbatim.
    ($fmt:literal) => {{
        #[cfg(feature = "log")]
        bevy::log::error!($fmt)
    }};
    ($err:expr) => {
        let _e = $err;
        #[cfg(feature = "log")]
        bevy::log::error!("{_e}")
    };
    ($message:literal, $err: expr) => {
        let _e = $err;
        #[cfg(feature = "log")]
        bevy::log::error!("{}: {_e}", $message)
    };
    ($($arg:tt)*) => {{
        #[cfg(feature = "log")]
        bevy::log::error!($($arg)*)
    }};
}

pub(crate) use vrm_error;

macro_rules! vrm_warn {
    // NOTE: This arm must stay above `$err:expr`, which would otherwise take a
    // lone literal and log its `{name}` placeholders verbatim.
    ($fmt:literal) => {{
        #[cfg(feature = "log")]
        bevy::log::warn!($fmt)
    }};
    ($err:expr) => {
        let _e = $err;
        #[cfg(feature = "log")]
        bevy::log::warn!("{_e}")
    };
    ($message:literal, $err: expr) => {
        let _e = $err;
        #[cfg(feature = "log")]
        bevy::log::warn!("{}: {_e}", $message)
    };
    ($($arg:tt)*) => {{
        #[cfg(feature = "log")]
        bevy::log::warn!($($arg)*)
    }};
}

pub(crate) use vrm_warn;
