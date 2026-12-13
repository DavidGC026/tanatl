#!/usr/bin/env bash
# Pin a local commit and materialize its checksum without publishing a tag.
set -euo pipefail
out=$(realpath -- "${1:?Indica un directorio de salida vacío}")
[[ -d $out && -z $(ls -A "$out") ]] || exit 1
cd "$(dirname "$0")/../.."
rev=$(git rev-parse --verify HEAD)
recipe=packaging/arch/PKGBUILD
tree=$(python3 -B packaging/production.py digest)
version=$(git show "$rev":package.json | node -p 'JSON.parse(require("fs").readFileSync(0,"utf8")).version')
# The hyphen separates pkgrel in Arch and is not valid inside pkgver.
version="${version/-rc./rc.}"
test "$(git show "$rev:$recipe" | sed -n 's/^pkgver=//p')" = "$version"
src="tanatl-$version"
git archive --format=tar.gz --prefix="$src/" -o "$out/$src.tar.gz" "$rev"
digest=$(sha256sum "$out/$src.tar.gz" | cut -d' ' -f1)
git show "$rev:$recipe" | sed "s/'SOURCE_SHA256'/'$digest'/;s/'SOURCE_COMMIT'/'$rev'/;s/'SOURCE_TREE'/'$tree'/" > "$out/PKGBUILD"
# Check the actual exported names as well as the source file checksum.
grep -Fxq "    export TANATL_SOURCE_COMMIT='$rev'" "$out/PKGBUILD"
grep -Fxq "    export TANATL_SOURCE_SHA256='$tree'" "$out/PKGBUILD"
grep -Fxq "sha256sums=('$digest')" "$out/PKGBUILD"
echo "Fuentes de $rev en $out"
