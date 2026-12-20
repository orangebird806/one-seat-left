"""Development-only fixed-seed checkpoint evaluation. Reports are create-new."""
import argparse,concurrent.futures,json,subprocess
from pathlib import Path
from bridge import DEFAULT
def main(args):
    out=Path(args.out);out.mkdir(parents=True,exist_ok=False)
    def evaluate(path):
        p=subprocess.run([str(DEFAULT),'arena','nn:'+str(path)+','+args.opponent,str(args.games),'0',str(args.seed)],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,check=True)
        data=json.loads(p.stdout);(out/(path.stem+'.json')).write_text(json.dumps(data,indent=2));print(path.stem,data['policies'][0]['win_share'],flush=True)
    paths=sorted(Path(args.models).glob(args.pattern or '*.json'))
    paths=[path for path in paths if 'schema' in json.loads(path.read_text(encoding='utf-8'))]
    if not paths:raise ValueError('No model checkpoints matched')
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:list(pool.map(evaluate,paths))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--models',required=True);p.add_argument('--out',required=True);p.add_argument('--pattern');p.add_argument('--games',type=int,default=400);p.add_argument('--seed',type=int,default=9000000);p.add_argument('--opponent',default='planner-v3');main(p.parse_args())
