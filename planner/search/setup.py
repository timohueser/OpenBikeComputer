"""Prepare local dependencies and the pinned query model."""
import argparse
import hashlib
import os
import shutil
import signal
import subprocess
import sys
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[1]))
MODEL_SHA = 'c57df7d21e76e3c680f3b0c97017ffc48ae27f7d302c7af3671a2c6030645770'


def run(*args, env=None):
    subprocess.run(args, cwd=ROOT, check=True, env=env)


def npm_ci(directory):
    """`npm ci` replaces node_modules and breaks a running Vite server, so it runs only for a changed lockfile."""
    lock = hashlib.sha256((directory / 'package-lock.json').read_bytes()).hexdigest()
    stamp = directory / 'node_modules/.obc-package-lock.sha256'
    if stamp.is_file() and stamp.read_text() == lock:
        return
    run('npm', 'ci', '--prefix', str(directory))
    stamp.write_text(lock)


def verify(path, expected):
    with path.open('rb') as stream:
        actual = hashlib.file_digest(stream, 'sha256').hexdigest()
    if actual != expected:
        raise SystemExit(f'{path}: SHA-256 {actual}, not the pinned {expected}')


def install_model(archive, data):
    """Install the exported runtime and check its label order against the decoder."""
    model = data / 'model'
    model.mkdir(exist_ok=True)
    with tarfile.open(archive) as tf:
        for name in ('labels.json', 'model.int8.onnx', 'tokenizer.json', 'tokenizer_config.json', 'LICENSE.txt'):
            member = tf.getmember(f'model/{name}')
            if not member.isfile():
                raise SystemExit(f'Invalid model member: {name}')
            with tf.extractfile(member) as src, (model / name).open('wb') as dest:
                shutil.copyfileobj(src, dest)
    sys.path.insert(0, str(ROOT / 'query'))
    from artifacts import check_labels
    check_labels(model)


def step():
    """The `obc data` step `planner/model`: the model of the `query-model` snapshot."""
    from tools import step_request

    request = step_request.read()
    (archive,) = step_request.files(request, 'query-model').values()
    verify(archive, MODEL_SHA)
    install_model(archive, Path(request['output']))


def main():
    from tools.data_registry import SOURCES

    ap = argparse.ArgumentParser()
    ap.add_argument('--data-dir', type=Path, default=ROOT / 'data')
    args = ap.parse_args()
    data = args.data_dir.resolve()
    data.mkdir(parents=True, exist_ok=True)
    npm_ci(ROOT)
    run('uv', 'sync', '--locked', '--project', str(ROOT.parents[1]),
        '--group', 'search-runtime', '--group', 'search-test',
        env={**os.environ, 'UV_PROJECT_ENVIRONMENT': str(ROOT / '.venv')})
    npm_ci(ROOT.parents[1] / 'builder/web')
    model = SOURCES['query-model']
    url = model['fetch']['url'].format(version=model['start'])
    archive = data / url.rsplit('/', 1)[1]
    if not archive.exists():
        part = archive.with_suffix('.part')
        request = urllib.request.Request(url, headers={'User-Agent': 'OpenBikeComputer search setup'})
        with urllib.request.urlopen(request, timeout=120) as source, part.open('wb') as destination:
            shutil.copyfileobj(source, destination)
        verify(part, MODEL_SHA)
        part.rename(archive)
    else:
        verify(archive, MODEL_SHA)
    install_model(archive, data)
    print(f'Search dependencies and model ready: {data}')


if __name__ == '__main__':
    def stop(_signum, _frame):
        raise KeyboardInterrupt
    signal.signal(signal.SIGTERM, stop)
    try:
        step() if sys.argv[1:] == ['--step'] else main()
    except KeyboardInterrupt:
        sys.exit(130)
