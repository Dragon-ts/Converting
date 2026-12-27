"""Smoke-test a desktop release binary before archiving it (Python 3.11+)."""
import os
import json
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path


target, platform = sys.argv[1:]
version = tomllib.loads(Path('Cargo.toml').read_text())['workspace']['package']['version']
windows = platform.startswith('windows-')
binary = Path('target', target, 'release', 'converting.exe' if windows else 'converting')
result = subprocess.run([binary, '--version'], check=True, capture_output=True, text=True)
if f'Converting {version}' not in result.stdout:
    raise RuntimeError('Unexpected version output')
if subprocess.run([binary, '--help']).returncode != 0:
    raise RuntimeError('Help command failed')
if subprocess.run([binary, '--not-a-flag']).returncode == 0:
    raise RuntimeError('Unknown arguments were accepted')

# Keep the crate notices and bundled font licenses with each desktop build.
metadata = json.loads(subprocess.check_output([
    'cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', target,
]))
notices = binary.parent / 'THIRD-PARTY.txt'
with notices.open('w', encoding='utf-8') as output:
    for package in metadata['packages']:
        if not package['source']:
            continue
        root = Path(package['manifest_path']).parent
        print(package['name'], package['version'], package['license'],
              package['repository'] or f"https://crates.io/crates/{package['name']}", file=output)
        for path in sorted(root.rglob('*')):
            if path.is_file() and path.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'OFL')):
                print(path.relative_to(root), path.read_text(encoding='utf-8', errors='replace'), sep='\n', file=output)
        print(file=output)

media = Path('target', 'media', platform)
engine = media / ('ffmpeg.exe' if windows else 'ffmpeg')
subprocess.run([engine, '-version'], check=True)
if not any((media / 'licenses').rglob('COPYING.GPLv3')):
    raise RuntimeError('Missing FFmpeg notices')
env = dict(os.environ, PATH=str(media.resolve()) + os.pathsep + os.environ['PATH'],
           CONVERTING_FFMPEG=str(engine.resolve()), CONVERTING_REQUIRE_ALL='1')
for crate in ('converting-audio', 'converting-video', 'converting-image'):
    subprocess.run(['cargo', 'test', '--locked', '--target', target, '-p', crate,
                    '--test', 'roundtrip', '--', '--ignored', '--nocapture'], check=True, env=env)
subprocess.run(['cargo', 'test', '--locked', '--target', target, '-p', 'converting',
                'encoded_preview_matches_saved_output', '--', '--ignored', '--nocapture'], check=True, env=env)
Path('dist').mkdir(exist_ok=True)
base = f'dist/Converting-{version}-{platform}'
if windows:
    with zipfile.ZipFile(base + '.zip', 'w', zipfile.ZIP_DEFLATED) as archive:
        archive.write(binary, binary.name)
        archive.write(notices, notices.name)
        for path in media.rglob('*'):
            if path.is_file():
                arcname = (Path('media') / path.relative_to(media)).as_posix()
                archive.write(path, arcname)
else:
    with tarfile.open(base + '.tar.gz', 'w:gz') as archive:
        archive.add(binary, binary.name)
        archive.add(notices, notices.name)
        archive.add(media, 'media')
