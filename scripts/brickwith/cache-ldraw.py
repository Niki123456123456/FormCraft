"""Optional bulk import from LDraw's complete.zip and ldrawunf.zip in .cache."""
import json
import re
from pathlib import Path
from zipfile import ZipFile

base = Path(__file__).resolve().parent
cache = base / ".cache"
files = {}
for filename, edition in [('complete.zip', 'official'), ('ldrawunf.zip', 'unofficial')]:
    archive = ZipFile(cache / filename)
    for entry in archive.namelist():
        path = entry.lower().removeprefix('ldraw/')
        if path.startswith(('p/', 'parts/')) and path.endswith('.dat'):
            url = f'https://library.ldraw.org/library/{edition}/{path}'
            files.setdefault(path.split('/', 1)[1], (archive, entry, url))

seen = set()


def collect(name):
    name = name.replace('\\', '/').lower()
    if name in seen:
        return
    seen.add(name)
    if name not in files:
        print('Missing', name)
        return
    archive, entry, url = files[name]
    target = cache / ('ldraw-' + name.replace('/', '_') + '.json')
    if target.exists():
        text = json.loads(target.read_text())['text']
    else:
        text = archive.read(entry).decode('utf-8-sig', errors='replace')
        target.write_text(json.dumps(dict(url=url, text=text)))
    for line in text.splitlines():
        if line.startswith('1 '):
            collect(line.split(maxsplit=14)[14].strip())


for item in json.loads((base / 'catalog.json').read_text()):
    if item.get('status') == 'failed' and item['id'] != item['code']:
        number = item['id']
        if re.fullmatch(r'[a-zA-Z0-9_-]+', number):
            aliases = {'19482': '19482-f1', '2827': '53400'}
            collect(aliases.get(number, number) + '.dat')
print(len(seen), 'references checked')
