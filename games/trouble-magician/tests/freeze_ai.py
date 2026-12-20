"""Create a new immutable source/binary checkpoint. Existing archives are never overwritten."""
from pathlib import Path
import hashlib,json,os,re,sys,zipfile

ROOT=Path(__file__).resolve().parents[1]
name=sys.argv[1] if len(sys.argv)>1 else 'expectimax-ai-2026-12-20-r4'
if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._-]*',name):raise SystemExit('Invalid checkpoint name')
output=ROOT/'releases'/(name+'.zip')
if output.exists() or output.with_suffix('.zip.sha256').exists():raise SystemExit('Checkpoint already exists; choose a NEW name')
previous={}
for p in (ROOT/'releases').glob('*.zip'):
    digest=hashlib.sha256(p.read_bytes()).hexdigest()
    checksum=p.with_suffix('.zip.sha256')
    if checksum.exists() and checksum.read_text(encoding='ascii').split()[0]!=digest:raise SystemExit('Previous checkpoint checksum failed: '+p.name)
    previous[p.name]=digest
files=[ROOT/n for n in ['Cargo.toml','Cargo.lock','README.md','Dockerfile','compose.yaml','start.ps1','.gitignore','.dockerignore','releases/README.md']]
for folder,pattern in [('crates','*'),('docs','*'),('reports/ai','*.json'),('tests','*.py'),('web/src','*'),('models','*.json'),('models','*.npz'),('tools','*.py'),('packaging','*')]:
    files.extend(p for p in (ROOT/folder).rglob(pattern) if p.is_file())
files.extend(p for p in (ROOT/'training').glob('*.py') if p.is_file())
for folder,pattern in [('models/round4','*.bin'),('reports/ai/round4','*.jsonl.gz'),('tools','*.html'),
                       ('training/round4','*.py'),('training/round4','*.md')]:
    files.extend(p for p in (ROOT/folder).rglob(pattern) if p.is_file())
files.append(ROOT/'training/requirements.txt')
files.extend(ROOT/'web'/n for n in ['package.json','package-lock.json','tsconfig.json','vite.config.ts','index.html'])
suffix='.exe' if os.name=='nt' else ''
folder=ROOT/'target/x86_64-pc-windows-gnu/release' if os.name=='nt' else ROOT/'target/release'
if len(sys.argv)>2:folder=ROOT/sys.argv[2]
programs=[folder/(n+suffix) for n in ['magician-ai','magician-server','magician-simulator']]
if not all(p.exists() for p in programs):raise SystemExit('Build release workspace first')
manifest=json.loads((ROOT/'models/round4/promotion.json').read_text(encoding='utf-8'))
if manifest['status']!='promoted':raise SystemExit('Finish verification before freezing a release')
included=set(files)
for path,digest in manifest['sha256'].items():
    p=ROOT/path
    if p not in included or hashlib.sha256(p.read_bytes()).hexdigest()!=digest:
        raise SystemExit('Missing or changed promotion artifact: '+path)
checks={}
with zipfile.ZipFile(output,'x',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as z:
    for p in sorted(set(files)):
        path=p.relative_to(ROOT).as_posix();checks[path]=hashlib.sha256(p.read_bytes()).hexdigest();z.write(p,path)
    for p in programs:
        data=p.read_bytes();path=('bin/windows-x86_64-gnu/' if os.name=='nt' else 'bin/host/')+p.name
        checks[path]=hashlib.sha256(data).hexdigest();z.write(p,path)
    z.writestr('CHECKSUMS.json',json.dumps(checks,indent=2))
    z.writestr('CHECKPOINT.json',json.dumps(dict(name=name,previous_checkpoints=previous),indent=2))
with zipfile.ZipFile(output) as z:
    assert z.testzip() is None
    for path,digest in checks.items():assert hashlib.sha256(z.read(path)).hexdigest()==digest
    assert not any(n.startswith(('data/','training/runs/','training/data/')) or 'node_modules' in n or '__pycache__' in n for n in z.namelist())
digest=hashlib.sha256(output.read_bytes()).hexdigest()
with output.with_suffix('.zip.sha256').open('x',encoding='ascii') as f:f.write(digest+'  '+output.name+'\n')
print('Frozen checkpoint:',output.name,'files:',len(checks),'bytes:',output.stat().st_size,'previous checkpoints verified:',len(previous))
