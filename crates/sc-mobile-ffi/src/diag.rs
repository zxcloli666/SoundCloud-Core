use sc_dsp::DspControl;

use crate::error::MobileError;

pub(crate) fn snapshot_json(control: &DspControl) -> Result<String, MobileError> {
    #[cfg(feature = "diag")]
    {
        let snap = control.stats().snapshot();
        serde_json::to_string(&snap).map_err(|err| MobileError::Internal {
            reason: err.to_string(),
        })
    }
    #[cfg(not(feature = "diag"))]
    {
        let _ = control;
        Err(MobileError::FeatureDisabled {
            feature: "diag".into(),
        })
    }
}

pub(crate) fn trace_json(control: &DspControl) -> Result<String, MobileError> {
    #[cfg(feature = "diag")]
    {
        let entries = control.trace().dump();
        serde_json::to_string(&entries).map_err(|err| MobileError::Internal {
            reason: err.to_string(),
        })
    }
    #[cfg(not(feature = "diag"))]
    {
        let _ = control;
        Err(MobileError::FeatureDisabled {
            feature: "diag".into(),
        })
    }
}

pub(crate) fn start_pre_tap(
    control: &DspControl,
    path: String,
    sample_rate: u32,
    channels: u16,
    max_secs: f32,
) -> Result<(), MobileError> {
    #[cfg(feature = "diag")]
    {
        control
            .pre_tap()
            .start(path, sample_rate, channels, max_secs)
            .map_err(|err| MobileError::Io {
                reason: err.to_string(),
            })
    }
    #[cfg(not(feature = "diag"))]
    {
        let _ = (control, path, sample_rate, channels, max_secs);
        Err(MobileError::FeatureDisabled {
            feature: "diag".into(),
        })
    }
}

pub(crate) fn start_post_tap(
    control: &DspControl,
    path: String,
    sample_rate: u32,
    channels: u16,
    max_secs: f32,
) -> Result<(), MobileError> {
    #[cfg(feature = "diag")]
    {
        control
            .post_tap()
            .start(path, sample_rate, channels, max_secs)
            .map_err(|err| MobileError::Io {
                reason: err.to_string(),
            })
    }
    #[cfg(not(feature = "diag"))]
    {
        let _ = (control, path, sample_rate, channels, max_secs);
        Err(MobileError::FeatureDisabled {
            feature: "diag".into(),
        })
    }
}

pub(crate) fn stop_taps(control: &DspControl) -> Result<(), MobileError> {
    #[cfg(feature = "diag")]
    {
        control.pre_tap().stop().map_err(|err| MobileError::Io {
            reason: err.to_string(),
        })?;
        control.post_tap().stop().map_err(|err| MobileError::Io {
            reason: err.to_string(),
        })?;
        Ok(())
    }
    #[cfg(not(feature = "diag"))]
    {
        let _ = control;
        Err(MobileError::FeatureDisabled {
            feature: "diag".into(),
        })
    }
}
