"""Smoke-test a desktop release binary before archiving it (Python 3.11+)."""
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

Path('dist').mkdir(exist_ok=True)
base = f'dist/Converting-{version}-{platform}'
if windows:
    with zipfile.ZipFile(base + '.zip', 'w', zipfile.ZIP_DEFLATED) as archive:
        archive.write(binary, binary.name)
else:
    with tarfile.open(base + '.tar.gz', 'w:gz') as archive:
        archive.add(binary, binary.name)
