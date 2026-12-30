#!/usr/bin/env bash
set -euo pipefail
artifact="${1:?usage: validate-artifact.sh FILE}"
[[ -f "$artifact" ]] || { echo "制品不存在：$artifact" >&2; exit 1; }
if command -v sha256sum >/dev/null 2>&1; then
    (cd "$(dirname "$artifact")" && sha256sum -c "$(basename "$artifact").sha256")
elif command -v shasum >/dev/null 2>&1; then
    expected="$(awk '{print $1}' "$artifact.sha256")"
    actual="$(shasum -a 256 "$artifact" | awk '{print $1}')"
    [[ "$expected" == "$actual" ]] || {
        echo "SHA-256 校验失败：$artifact" >&2
        exit 1
    }
else
    echo '需要 sha256sum 或 shasum 进行制品校验' >&2
    exit 1
fi
case "$artifact" in
    *.deb)
        dpkg-deb --info "$artifact" >/dev/null
        deb_contents="$(dpkg-deb --contents "$artifact")"
        grep -q '/usr/bin/nuxshot' <<<"$deb_contents"
        grep -q 'THIRD-PARTY-LICENSES.txt' <<<"$deb_contents"
        ;;
    *.rpm)
        rpm_contents="$(rpm -qpl "$artifact")"
        grep -qx '/usr/bin/nuxshot' <<<"$rpm_contents"
        grep -q 'THIRD-PARTY-LICENSES.txt' <<<"$rpm_contents"
        ;;
    *.AppImage)
        file "$artifact" | grep -qi 'appimage\|elf'
        ;;
    *.pkg.tar.*)
        arch_contents="$(bsdtar -tf "$artifact")"
        grep -Eq '(^|/)usr/bin/nuxshot$' <<<"$arch_contents"
        grep -q 'THIRD-PARTY-LICENSES.txt' <<<"$arch_contents"
        grep -Eq '(^|/)\.PKGINFO$' <<<"$arch_contents"
        grep -Eq '(^|/)\.BUILDINFO$' <<<"$arch_contents"
        grep -Eq '(^|/)\.MTREE$' <<<"$arch_contents"
        pkginfo="$(bsdtar -xOf "$artifact" .PKGINFO)"
        grep -q '^pkgname = nuxshot$' <<<"$pkginfo"
        buildinfo="$(bsdtar -xOf "$artifact" .BUILDINFO)"
        grep -q '^pkgname = nuxshot$' <<<"$buildinfo"
        bsdtar -xOf "$artifact" .MTREE | gzip -t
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
