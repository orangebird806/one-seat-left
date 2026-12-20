import json,os,subprocess
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
DEFAULT=ROOT/('target/x86_64-pc-windows-gnu/release/magician-ai.exe' if os.name=='nt' else 'target/release/magician-ai')
if os.name=='nt' and not DEFAULT.exists():DEFAULT=ROOT/'target/release/magician-ai.exe'
if os.environ.get('MAGICIAN_AI_EXE'):DEFAULT=Path(os.environ['MAGICIAN_AI_EXE']).resolve()
class Bridge:
    def __init__(self,exe=DEFAULT):self.p=subprocess.Popen([str(exe),'learn-env'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf-8',bufsize=1)
    def call(self,**cmd):
        self.p.stdin.write(json.dumps(cmd,separators=(',',':'))+'\n');self.p.stdin.flush();line=self.p.stdout.readline()
        if not line:raise RuntimeError('Rust environment exited')
        data=json.loads(line)
        if 'error' in data:raise ValueError(data['error'])
        return data
    def close(self):
        self.p.stdin.close();self.p.wait(timeout=10);self.p.stdout.close()
    def __enter__(self):return self
    def __exit__(self,*args):self.close()
def arrays(frames):
    import numpy as np
    return (np.array([f['features']['x'] for f in frames],dtype='f4'),np.array([f['features']['base'] for f in frames],dtype='f4'),np.array([f['features']['mask'] for f in frames],dtype=bool),np.array([f['features']['teacher'] for f in frames],dtype='i8'))
