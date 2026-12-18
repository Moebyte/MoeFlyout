//! Ultra-light on-demand Windows Media (GSMTC) controller via WinRT.
//! Zero persistent background threads when disabled; reads track metadata, playback status,
//! and album art bytes on demand for native Direct2D rendering.

#[derive(Debug, Clone)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub thumbnail_bytes: Option<Vec<u8>>,
}

#[cfg(windows)]
mod imp {
    use super::MediaState;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    fn with_current_session<F, R>(f: F) -> Option<R>
    where
        F: FnOnce(GlobalSystemMediaTransportControlsSession) -> Option<R>,
    {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let should_uninit = hr.is_ok();
            let result = (|| {
                let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .ok()?
                    .get()
                    .ok()?;
                let session = mgr.GetCurrentSession().ok()?;
                f(session)
            })();
            if should_uninit {
                CoUninitialize();
            }
            result
        }
    }

    pub fn query_current_media() -> Option<MediaState> {
        with_current_session(|session| {
            let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let title = props.Title().ok()?.to_string();
            let artist = props.Artist().ok().map(|s| s.to_string()).unwrap_or_default();
            if title.trim().is_empty() && artist.trim().is_empty() {
                return None;
            }

            let is_playing = session
                .GetPlaybackInfo()
                .ok()
                .and_then(|info| info.PlaybackStatus().ok())
                .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);

            let thumbnail_bytes = props.Thumbnail().ok().and_then(|thumb_ref| {
                let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
                let size = stream.Size().ok()?;
                if size == 0 || size > 4 * 1024 * 1024 {
                    return None;
                }
                let input = stream.GetInputStreamAt(0).ok()?;
                let reader = DataReader::CreateDataReader(&input).ok()?;
                let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
                let mut buf = vec![0u8; loaded as usize];
                reader.ReadBytes(&mut buf).ok()?;
                Some(buf)
            });

            Some(MediaState {
                title,
                artist,
                is_playing,
                thumbnail_bytes,
            })
        })
    }

    pub fn media_toggle_play_pause() {
        let _ = with_current_session(|session| {
            let _ = session.TryTogglePlayPauseAsync().ok()?.get();
            Some(())
        });
    }

    pub fn media_next() {
        let _ = with_current_session(|session| {
            let _ = session.TrySkipNextAsync().ok()?.get();
            Some(())
        });
    }

    pub fn media_previous() {
        let _ = with_current_session(|session| {
            let _ = session.TrySkipPreviousAsync().ok()?.get();
            Some(())
        });
    }
}

#[cfg(not(windows))]
mod imp {
    use super::MediaState;

    pub fn query_current_media() -> Option<MediaState> {
        None
    }
    pub fn media_toggle_play_pause() {}
    pub fn media_next() {}
    pub fn media_previous() {}
}

pub use imp::{media_next, media_previous, media_toggle_play_pause, query_current_media};
