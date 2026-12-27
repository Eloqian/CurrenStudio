use std::{fmt, fs, io, path::Path};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, format::Writer};
use tracing_subscriber::registry::LookupSpan;

fn rotate(directory: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(directory)?;
    let current = directory.join("curren-studio.log");
    match fs::rename(&current, directory.join("curren-studio.previous.log")) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::File::create(current)
}

/// User-controlled fields, free-form errors and OCR payloads stay out of the file.
/// Startup call sites can attach a fixed description with the public_event field.
struct DiskEvent;

struct PublicEvent<'a, 'b>(&'a mut Writer<'b>);

impl Visit for PublicEvent<'_, '_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "public_event" {
            let _ = write!(self.0, " {value}");
        }
    }

    fn record_debug(&mut self, _: &Field, _: &dyn fmt::Debug) {}
}

impl<S, N> FormatEvent<S, N> for DiskEvent
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| fmt::Error)?
            .as_millis();
        write!(
            writer,
            "{time} {} {}:{}",
            meta.level(),
            meta.target(),
            meta.line().unwrap_or(0)
        )?;
        event.record(&mut PublicEvent(&mut writer));
        writeln!(writer)
    }
}

pub(crate) fn init(directory: Option<&Path>) {
    use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let file = directory.and_then(|path| rotate(path).ok()).map(|handle| {
        tracing_subscriber::fmt::layer()
            .event_format(DiskEvent)
            .with_writer(std::sync::Mutex::new(handle))
            .with_ansi(false)
    });
    let console = (cfg!(debug_assertions) || directory.is_none()).then(|| {
        tracing_subscriber::fmt::layer()
            .with_writer(io::stderr)
            .with_ansi(false)
    });
    tracing_subscriber::registry()
        .with(filter)
        .with(file)
        .with(console)
        .init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn log_rotation_keeps_the_two_most_recent_launches() {
        let root = std::env::temp_dir().join(format!("curren-log-rotation-{}", std::process::id()));
        for text in ["one", "two", "three"] {
            rotate(&root).unwrap().write_all(text.as_bytes()).unwrap();
        }
        assert_eq!(
            fs::read_to_string(root.join("curren-studio.log")).unwrap(),
            "three"
        );
        assert_eq!(
            fs::read_to_string(root.join("curren-studio.previous.log")).unwrap(),
            "two"
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_file(root.join("curren-studio.log")).unwrap();
        fs::remove_file(root.join("curren-studio.previous.log")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn disk_log_records_only_stable_descriptions() {
        let path =
            std::env::temp_dir().join(format!("curren-log-fields-{}.txt", std::process::id()));
        let file = fs::File::create(&path).unwrap();
        let subscriber = tracing_subscriber::fmt()
            .event_format(DiskEvent)
            .with_writer(std::sync::Mutex::new(file))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(
                public_event = "started",
                player = "private nickname",
                account_id = 9876543210u64,
                "arbitrary secret {}",
                "bearer value"
            );
        });
        let text = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(text.contains("started"));
        for sensitive in [
            "private nickname",
            "9876543210",
            "arbitrary secret",
            "bearer value",
        ] {
            assert!(!text.contains(sensitive));
        }
    }
}
