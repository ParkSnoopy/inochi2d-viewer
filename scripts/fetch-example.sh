#!/usr/bin/env bash
# Downloads the CC-BY 4.0 "Aka" example puppet used by the Example button.
set -euo pipefail
cd "$(dirname "$0")/.."

mkdir -p assets
if [ -s assets/example.inx ]; then
	echo "assets/example.inx already present"
	exit 0
fi

url="https://media.githubusercontent.com/media/Inochi2D/example-models/main/Aka.inx"
echo "Downloading $url"
curl -L --fail --progress-bar "$url" -o assets/example.inx
echo "Saved assets/example.inx"
