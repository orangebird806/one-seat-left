"""Compact residual actor/critic with NumPy backprop and Adam. Serving uses the same Rust MLP."""
import json
from pathlib import Path
import numpy as np
INPUT,ACTIONS=256,14
SCHEMA='public-belief-256-v1'
def softmax(logits,mask):
    z=np.where(mask,logits,-1e9);z=z-z.max(axis=1,keepdims=True)
    p=np.exp(z)*mask
    return p/p.sum(axis=1,keepdims=True)
class Model:
    def __init__(self,seed=1,widths=(128,64),separate_critic=False,gated_prior=False):
        self.prior_scale=1.
        self.temperature=1.
        rng=np.random.default_rng(seed);h1,h2=widths
        self.p={'w1':(rng.standard_normal((h1,INPUT))/np.sqrt(INPUT)).astype('f4'),'b1':np.zeros(h1,'f4'),
                'w2':(rng.standard_normal((h2,h1))/np.sqrt(h1)).astype('f4'),'b2':np.zeros(h2,'f4'),
                'wp':np.zeros((ACTIONS,h2),'f4'),'bp':np.zeros(ACTIONS,'f4'),
                'wv':(rng.standard_normal((1,h2))*.01).astype('f4'),'bv':np.zeros(1,'f4')}
        if separate_critic:
            for k in ['w1','b1','w2','b2']:self.p['c'+k]=self.p[k].copy()
        if gated_prior:self.p.update(wg=np.zeros((1,h2),'f4'),bg=np.zeros(1,'f4'))
        self.m={k:np.zeros_like(v) for k,v in self.p.items()};self.v={k:np.zeros_like(v) for k,v in self.p.items()};self.t=0
    def split_critic(self):
        if 'cw1' not in self.p:
            for k in ['w1','b1','w2','b2']:
                self.p['c'+k]=self.p[k].copy();self.m['c'+k]=np.zeros_like(self.p[k]);self.v['c'+k]=np.zeros_like(self.p[k])
    def enable_gate(self):
        if 'wg' not in self.p:
            self.p['wg']=np.zeros((1,len(self.p['b2'])),'f4');self.p['bg']=np.zeros(1,'f4')
            for k in ['wg','bg']:self.m[k]=np.zeros_like(self.p[k]);self.v[k]=np.zeros_like(self.p[k])
    def forward(self,x,base,mask):
        p=self.p;h1=np.tanh(x@p['w1'].T+p['b1']);h2=np.tanh(h1@p['w2'].T+p['b2'])
        cache=(x,h1,h2);value_h=h2
        if 'cw1' in p:
            c1=np.tanh(x@p['cw1'].T+p['cb1']);c2=np.tanh(c1@p['cw2'].T+p['cb2']);value_h=c2;cache=(x,h1,h2,c1,c2)
        scale=self.prior_scale*(1+np.tanh(h2@p['wg'].T+p['bg'])) if 'wg' in p else self.prior_scale
        logits=base*scale+h2@p['wp'].T+p['bp'];values=(value_h@p['wv'].T+p['bv'])[:,0]
        return softmax(logits/self.temperature,mask),values,cache
    def backward(self,cache,dlogits,dvalue,dgate=None):
        x,h1,h2=cache[:3];p=self.p;g={};separate='cw1' in p
        g['wp']=dlogits.T@h2;g['bp']=dlogits.sum(0);g['wv']=dvalue[None,:]@(cache[4] if separate else h2);g['bv']=np.array([dvalue.sum()],dtype='f4')
        gate_grad=0
        if 'wg' in p:
            if dgate is None:dgate=np.zeros(len(x))
            g['wg']=dgate[None,:]@h2;g['bg']=np.array([dgate.sum()],dtype='f4');gate_grad=dgate[:,None]*p['wg']
        dh2=(dlogits@p['wp']+gate_grad+(0 if separate else dvalue[:,None]*p['wv']))*(1-h2*h2)
        g['w2']=dh2.T@h1;g['b2']=dh2.sum(0);dh1=(dh2@p['w2'])*(1-h1*h1)
        g['w1']=dh1.T@x;g['b1']=dh1.sum(0)
        if separate:
            c1,c2=cache[3:];dc2=(dvalue[:,None]*p['wv'])*(1-c2*c2)
            g['cw2']=dc2.T@c1;g['cb2']=dc2.sum(0);dc1=(dc2@p['cw2'])*(1-c1*c1)
            g['cw1']=dc1.T@x;g['cb1']=dc1.sum(0)
        return g
    def loss(self,x,base,mask,actions,returns,*,oldlog=None,advantages=None,teacher=None,entropy=.002,anchor=.01,vf=.5,clip=.2):
        p,value,cache=self.forward(x,base,mask);b=len(x);logp=np.log(np.maximum(p,1e-30));chosen=logp[np.arange(b),actions]
        target=np.eye(ACTIONS,dtype='f4')[actions]
        if oldlog is None:
            policy_loss=-chosen.mean();dlogits=(p-target)/b
        else:
            ratio=np.exp(np.clip(chosen-oldlog,-20,20));clipped=np.clip(ratio,1-clip,1+clip)
            policy_loss=-np.minimum(ratio*advantages,clipped*advantages).mean()
            active=(np.abs(chosen-oldlog)<20)&~(((advantages>=0)&(ratio>1+clip))|((advantages<0)&(ratio<1-clip)))
            factor=-advantages*ratio*active/b;dlogits=factor[:,None]*(target-p)
        h=-(p*logp).sum(1);dlogits+=entropy*p*(logp+h[:,None])/b
        regularization=0.
        if teacher is not None:
            regularization=-anchor*(teacher*logp).sum(1).mean();dlogits+=anchor*(p-teacher)/b
        value_loss=vf*np.square(value-returns).mean();dvalue=2*vf*(value-returns)/b
        dgate=None
        if 'wg' in self.p:
            gate=np.tanh(cache[2]@self.p['wg'].T+self.p['bg'])[:,0]
            dgate=(dlogits/self.temperature*base).sum(1)*self.prior_scale*(1-gate*gate)
        grads=self.backward(cache,dlogits/self.temperature,dvalue,dgate)
        total=policy_loss+value_loss-entropy*h.mean()+regularization
        metrics=dict(loss=float(total),policy=float(policy_loss),value=float(value_loss),entropy=float(h.mean()),agreement=float((p.argmax(1)==actions).mean()))
        if oldlog is not None:metrics.update(kl=float((ratio-1-(chosen-oldlog)).mean()),old_approx_kl=float((oldlog-chosen).mean()),clip_fraction=float((np.abs(ratio-1)>clip).mean()))
        return metrics,grads
    def update(self,grads,lr=3e-4,max_norm=.5):
        norm=np.sqrt(sum(float(np.square(g.astype('f8')).sum()) for g in grads.values()));
        if not np.isfinite(norm):raise FloatingPointError('Non-finite gradient')
        scale=min(1.,max_norm/(norm+1e-12));self.t+=1
        for k in self.p:
            g=(grads[k]*scale).astype('f4');self.m[k]=.9*self.m[k]+.1*g;self.v[k]=.999*self.v[k]+.001*g*g
            self.p[k]-=lr*(self.m[k]/(1-.9**self.t))/(np.sqrt(self.v[k]/(1-.999**self.t))+1e-8)
        return norm
    def export(self,path,ident):
        def layer(w,b):return dict(weight=self.p[w].tolist(),bias=self.p[b].tolist())
        data=dict(schema=SCHEMA,id=ident,prior_scale=self.prior_scale,hidden=[layer('w1','b1'),layer('w2','b2')],actor=layer('wp','bp'),critic=layer('wv','bv'))
        if 'cw1' in self.p:data.update(schema='public-belief-256-v2',critic_hidden=[layer('cw1','cb1'),layer('cw2','cb2')])
        if 'wg' in self.p:data.update(schema='public-belief-256-v3',gate=layer('wg','bg'))
        Path(path).write_text(json.dumps(data,separators=(',',':')),encoding='utf-8')
    def save(self,path,rng,metadata):
        data={'temperature':np.array(self.temperature),'prior_scale':np.array(self.prior_scale),**self.p,**{'m_'+k:v for k,v in self.m.items()},**{'v_'+k:v for k,v in self.v.items()},'step':np.array(self.t),'rng':np.array(json.dumps(rng.bit_generator.state)),'metadata':np.array(json.dumps(metadata))}
        with open(path,'xb') as f:np.savez_compressed(f,**data)
    @classmethod
    def load(cls,path):
        with np.load(path,allow_pickle=False) as d:
            model=cls(1,(len(d['b1']),len(d['b2'])),separate_critic='cw1' in d,gated_prior='wg' in d);model.p={k:d[k].copy() for k in model.p};model.m={k:d['m_'+k].copy() for k in model.p};model.v={k:d['v_'+k].copy() for k in model.p};model.t=int(d['step'])
            rng=np.random.default_rng();rng.bit_generator.state=json.loads(str(d['rng']));metadata=json.loads(str(d['metadata']))
            model.prior_scale=float(d['prior_scale']) if 'prior_scale' in d else 1.
            model.temperature=float(d['temperature']) if 'temperature' in d else 1.
        return model,rng,metadata
