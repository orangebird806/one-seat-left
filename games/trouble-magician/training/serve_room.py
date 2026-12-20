"""Opt-in external NN player. Token comes from an environment variable, never a CLI argument."""
import argparse,json,os,subprocess,time,urllib.request,urllib.error
from pathlib import Path
from bridge import DEFAULT
def main():
    p=argparse.ArgumentParser();p.add_argument('--url',default='http://127.0.0.1:3000');p.add_argument('--room',required=True);p.add_argument('--model',required=True);p.add_argument('--token-env',default='MAGICIAN_BOT_TOKEN');p.add_argument('--exe',default=str(DEFAULT));p.add_argument('--seed',type=int,default=1);args=p.parse_args()
    token=os.environ[args.token_env];base=args.url.rstrip('/')+'/api/rooms/'+args.room.upper()
    def http(path,body=None):
        req=urllib.request.Request(base+path,data=None if body is None else json.dumps(body).encode(),headers={'Authorization':'Bearer '+token,'Content-Type':'application/json'})
        with urllib.request.urlopen(req,timeout=20) as response:return json.load(response)
    proc=subprocess.Popen([args.exe],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf-8',bufsize=1)
    def call(cmd):
        proc.stdin.write(json.dumps(cmd)+'\n');proc.stdin.flush();r=json.loads(proc.stdout.readline())
        if 'error' in r:raise RuntimeError(r['error'])
        return r
    try:
        loaded=call(dict(op='load_network',path=str(Path(args.model).resolve()),seed=args.seed));print('Loaded experimental model:',loaded['model'],flush=True)
        previous=-1;ready=False
        while True:
            state=http('/state');seat=state['seat']
            if seat is None or state['seats'][seat]['kind']!='ai':raise RuntimeError('Use an AI seat token, not an observing host token')
            if state['seats'][seat]['difficulty']!='expert':raise RuntimeError('Use an expert-profile external AI seat for this research model')
            if state['game'] is None:
                if not ready:http('/ready',dict(difficulty='expert'));ready=True
                time.sleep(.15);continue
            game=state['game']
            if game['phase']=='finished':print('Game finished; winners:',game['winners']);break
            if state['revision']!=previous:
                call(dict(op='observe',observation=game));previous=state['revision']
                if game['legal_actions']:
                    d=call(dict(op='decide',observation=game))
                    try:http('/actions',dict(revision=state['revision'],action=d['action']))
                    except urllib.error.HTTPError as e:
                        if e.code!=409:raise
                    else:print('Played',d['action'],flush=True)
            time.sleep(.15)
    finally:
        proc.stdin.close();proc.wait(timeout=10);proc.stdout.close()
if __name__=='__main__':main()
