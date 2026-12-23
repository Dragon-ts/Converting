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
with tempfile.TemporaryDirectory() as directory:
    source = Path(directory, 'input.txt')
    dest = Path(directory, 'output.txt')
    source.write_bytes(b'a\r\nb\rc')
    subprocess.run([binary, source, dest], check=True)
    if dest.read_bytes() != b'a\nb\nc':
        raise RuntimeError('Unexpected conversion output')
    dest.write_bytes(b'protected')
    if subprocess.run([binary, source, dest]).returncode == 0 or dest.read_bytes() != b'protected':
        raise RuntimeError('Existing output was not protected')
    source.write_bytes(b'\xff')
    dest.unlink()
    if subprocess.run([binary, source, dest]).returncode == 0 or list(Path(directory).iterdir()) != [source]:
        raise RuntimeError('Invalid input was accepted or output leaked')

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
if not any((media / 'licenses').rglob('COPYING.LGPLv3')):
    raise RuntimeError('Missing FFmpeg notices')
env = dict(os.environ, PATH=str(media.resolve()) + os.pathsep + os.environ['PATH'],
           CONVERTING_FFMPEG=str(engine.resolve()), CONVERTING_REQUIRE_ALL='1')
subprocess.run(['cargo', 'test', '--locked', '--target', target, '-p', 'converting-audio',
                '--test', 'roundtrip', '--', '--ignored', '--nocapture'], check=True, env=env)
Path('dist').mkdir(exist_ok=True)
base = f'dist/Converting-{version}-{platform}'
if windows:
    with zipfile.ZipFile(base + '.zip', 'w', zipfile.ZIP_DEFLATED) as archive:
        archive.write(binary, binary.name)
        archive.write(notices, notices.name)
        for path in media.rglob('*'):
            if path.is_file():
                archive.write(path, Path('media') / path.relative_to(media))
else:
    with tarfile.open(base + '.tar.gz', 'w:gz') as archive:
        archive.add(binary, binary.name)
        archive.add(notices, notices.name)
        archive.add(media, 'media')
