//! Unit tests for `AudioPipeline` runtime stream failure state transitions.

use super::{AudioPipeline, streams::StreamKind};
use crate::types::AudioDeviceStatus;

#[test]
fn input_stream_error_degrades_ready_to_listen_only_once() {
    let (mut pipeline, errors) = AudioPipeline::ready_for_test("USB Mic", "Headphones");
    assert_eq!(pipeline.poll_status_change(), None);

    errors.record(StreamKind::Input, "mic unplugged".to_owned());
    errors.record(StreamKind::Input, "second input error".to_owned());

    let next = pipeline.poll_status_change();
    assert_eq!(
        next,
        Some(AudioDeviceStatus::ListenOnly {
            output_name: "Headphones".to_owned(),
            reason: "mic unplugged".to_owned(),
        })
    );
    assert_eq!(
        pipeline.status(),
        &AudioDeviceStatus::ListenOnly {
            output_name: "Headphones".to_owned(),
            reason: "mic unplugged".to_owned(),
        }
    );
    // Subsequent polls and repeated input errors do not re-emit or spam.
    assert_eq!(pipeline.poll_status_change(), None);
    errors.record(StreamKind::Input, "late input error".to_owned());
    assert_eq!(pipeline.poll_status_change(), None);
}

#[test]
fn output_stream_error_degrades_ready_and_listen_only_to_unavailable_once() {
    // Ready -> Unavailable
    let (mut ready_pipeline, ready_errors) = AudioPipeline::ready_for_test("USB Mic", "Headphones");
    ready_errors.record(StreamKind::Output, "speakers disconnected".to_owned());
    ready_errors.record(StreamKind::Output, "duplicate output error".to_owned());

    assert_eq!(
        ready_pipeline.poll_status_change(),
        Some(AudioDeviceStatus::Unavailable {
            reason: "speakers disconnected".to_owned(),
        })
    );
    assert_eq!(ready_pipeline.poll_status_change(), None);
    ready_errors.record(StreamKind::Output, "late output error".to_owned());
    assert_eq!(ready_pipeline.poll_status_change(), None);

    // ListenOnly -> Unavailable
    let (mut listen_pipeline, listen_errors) =
        AudioPipeline::ready_for_test("USB Mic", "Headphones");
    listen_errors.record(StreamKind::Input, "mic lost".to_owned());
    assert!(matches!(
        listen_pipeline.poll_status_change(),
        Some(AudioDeviceStatus::ListenOnly { .. })
    ));

    listen_errors.record(StreamKind::Output, "output lost".to_owned());
    assert_eq!(
        listen_pipeline.poll_status_change(),
        Some(AudioDeviceStatus::Unavailable {
            reason: "output lost".to_owned(),
        })
    );
    assert_eq!(listen_pipeline.poll_status_change(), None);
}
