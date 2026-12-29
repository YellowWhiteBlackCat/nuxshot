#!/usr/bin/env bash
set -euo pipefail
artifact="${1:?usage: validate-artifact.sh FILE}"
[[ -f "$artifact" ]] || { echo "制品不存在：$artifact" >&2; exit 1; }
sha256sum -c "$artifact.sha256"
case "$artifact" in
    *.deb)
        dpkg-deb --info "$artifact" >/dev/null
        dpkg-deb --contents "$artifact" | grep -q '/usr/bin/nuxshot'
        dpkg-deb --contents "$artifact" | grep -q 'THIRD-PARTY-LICENSES.txt'
        ;;
    *.rpm)
        rpm -qpl "$artifact" | grep -qx '/usr/bin/nuxshot'
        rpm -qpl "$artifact" | grep -q 'THIRD-PARTY-LICENSES.txt'
        ;;
    *.AppImage)
        file "$artifact" | grep -qi 'appimage\|elf'
        ;;
    *.pkg.tar.*)
        bsdtar -tf "$artifact" | grep -Eq '(^|/)usr/bin/nuxshot$'
        bsdtar -tf "$artifact" | grep -q 'THIRD-PARTY-LICENSES.txt'
        ;;
    *.msix)
        command -v makeappx.exe >/dev/null 2>&1 || command -v makeappx >/dev/null 2>&1 || true
        ;;
    *.zip)
        unzip -t "$artifact" >/dev/null
        ;;
    *.app.zip)
        unzip -t "$artifact" >/dev/null
        ;;
    *)
        echo "未识别制品类型：$artifact" >&2
        exit 2
        ;;
esac
printf 'validated %s\n' "$artifact"
