#!/usr/bin/env bash
# Installs what the Linux jobs of ci.yml need, in two steps, so that ci.yml can restore stored packages between them:
#   ci-linux.sh prepare <package...>   chooses a mirror that answers and names the entry with the packages
#   ci-linux.sh install                installs those packages and the linker of ci-profile.toml
# A stored package only saves its download. The lists of apt are always fetched, and they decide what is installed.
set -euo pipefail

etc=${APT_ETC:-/etc/apt}
archives=${APT_ARCHIVES:-/var/cache/apt/archives}
packages=$RUNNER_TEMP/apt-packages
mold=2.42.1
mold_sum=6ff270c9bf07d2bec5c98aa324eb7c4daf6a1a4d815c05ff1708049616047855

# About 1.4 MB. A mirror that cannot send it in 10 seconds would hold up every download that follows.
answers() {
  curl -fsS --connect-timeout 5 --max-time 10 -o /dev/null "http://$1/ubuntu/dists/noble/main/binary-amd64/Packages.xz"
}

# The mirror that the machine asks first. GitHub lists one that is near in this file.
current() {
  local first
  first=$(grep -m1 -oE 'https?://[^/[:space:]]+/ubuntu' "$etc/apt-mirrors.txt" 2>/dev/null || true)
  first=${first#*://}
  echo "${first:+${first%/ubuntu}}"
}

switch() {
  local from=$1 to
  for to in archive.ubuntu.com us.archive.ubuntu.com; do
    if [[ "$to" != "$from" ]] && answers "$to"; then
      echo "::notice::The package mirror $from is slow or does not answer. $to is used instead."
      sudo find "$etc" -type f \( -name apt-mirrors.txt -o -name '*.list' -o -name '*.sources' \) \
        -exec perl -pi -e "s#https?://${from//./\\.}/#http://$to/#g" {} +
      return
    fi
  done
  echo "::warning::No package mirror answered in time. The machine keeps its own settings."
}

fetch() {
  local names=() name
  while IFS= read -r name; do names+=("$name"); done < "$packages"
  sudo apt-get update && sudo apt-get install -y --no-install-recommends "${names[@]}"
}

case "${1:-}" in
  prepare)
    shift
    (($#)) || { echo 'Name the packages to install.' >&2; exit 1; }
    printf '%s\n' "$@" > "$packages"
    sudo tee "$etc/apt.conf.d/zz-ci" > /dev/null <<'CONF'
Acquire::http::Timeout "15";
Acquire::https::Timeout "15";
Acquire::Retries "3";
APT::Keep-Downloaded-Packages "true";
CONF
    from=$(current)
    from=${from:-azure.archive.ubuntu.com}
    answers "$from" || switch "$from"
    # The step that restores the packages runs without root.
    sudo chown "$(id -u)" "$archives"
    # Each new image brings newer packages, so the entry is made again. Until then the last one still saves most of it.
    prefix=apt-${ImageOS:-ubuntu24}-$(sha256sum "$packages" | cut -c1-20)-
    printf 'prefix=%s\nkey=%s%s\n' "$prefix" "$prefix" "${ImageVersion:-0}" >> "$GITHUB_OUTPUT"
    ;;
  install)
    if ! fetch; then
      from=$(current)
      switch "${from:-azure.archive.ubuntu.com}"
      fetch
    fi
    # Leaves out what the mirrors no longer offer, so that an entry does not grow from image to image.
    sudo apt-get autoclean > /dev/null
    archive=$RUNNER_TEMP/mold.tar.gz
    node scripts/download.mjs -o "$archive" \
      "https://github.com/rui314/mold/releases/download/v$mold/mold-$mold-x86_64-linux.tar.gz"
    echo "$mold_sum  $archive" | sha256sum -c -
    sudo tar -xzf "$archive" -C /usr/local --strip-components=1
    mold --version
    ;;
  *)
    echo 'Usage: ci-linux.sh prepare <package...> | install' >&2
    exit 1
    ;;
esac
