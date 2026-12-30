#!/usr/bin/env bash
set -Eeuo pipefail

# Keep the PipeWire architecture from regressing into per-frame Portal
# session creation. The provider owns a sync facade, while PipeWire handles
# and the Portal session stay on one dedicated worker thread.

root="$(cd "$(dirname "$0")/.." && pwd)"
pipewire="$root/src/platform/pipewire.rs"
portal="$root/src/platform/linux_portal.rs"

python3 - "$pipewire" "$portal" <<'PY'
from pathlib import Path
import sys

pipewire = Path(sys.argv[1]).read_text()
portal = Path(sys.argv[2]).read_text()

required_pipewire = (
    "StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS",
    "fn video_format_pod(desired_size: Option<(u32, u32)>)",
    "pub logical_size: (u32, u32)",
    "state.empty_dequeues = state.empty_dequeues.saturating_add(1)",
    "let frame = state.frame.take()",
    "data_type == spa::buffer::DataType::DmaBuf",
    "MmapOptions::new().offset(mapoffset)",
)
required_portal = (
    "struct PortalPipeWireWorker",
    'name("nuxshot-pipewire-capture"',
    "super::portal_request::call(",
    "capture_with_worker_session",
    "connection.open_stream",
    "PipeWire ScreenCast node id matched multiple registry entries",
    "pixels: frame.pixels",
)

missing = [item for item in required_pipewire if item not in pipewire]
missing += [item for item in required_portal if item not in portal]
if missing:
    for item in missing:
        print(f"PIPEWIRE_CONTRACT_MISSING {item}", file=sys.stderr)
    raise SystemExit(1)

provider_start = portal.find("impl CaptureProvider for PortalPipeWireCapture")
if provider_start < 0:
    print("PIPEWIRE_CONTRACT_MISSING provider implementation", file=sys.stderr)
    raise SystemExit(1)
provider = portal[provider_start:]
if "PortalScreenCast::connect(self.connection.clone())" in provider:
    print(
        "PIPEWIRE_CONTRACT_REGRESSION provider creates a Portal session per capture",
        file=sys.stderr,
    )
    raise SystemExit(1)

print("PASS PipeWire architecture guard")
PY
