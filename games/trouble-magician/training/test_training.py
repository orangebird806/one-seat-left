import os
os.environ['OPENBLAS_NUM_THREADS']='2'
import json,tempfile,unittest
from pathlib import Path
import numpy as np
from model import Model
from train import gae
from bridge import Bridge,arrays
class TrainingTests(unittest.TestCase):
    def test_gated_prior_preservation_and_gradients(self):
        rng=np.random.default_rng(53);m=Model(11,(8,6),separate_critic=True);m.temperature=.6
        x=rng.normal(size=(4,256));base=rng.normal(size=(4,14));mask=np.ones((4,14),bool)
        p,v,_=m.forward(x,base,mask);m.enable_gate();p2,v2,_=m.forward(x,base,mask)
        np.testing.assert_array_equal(p,p2);np.testing.assert_array_equal(v,v2)
        m.p={k:val.astype('f8') for k,val in m.p.items()};m.p['wg'][:]=rng.normal(0,.1,m.p['wg'].shape)
        a=np.array([0,1,2,3]);ret=rng.random(4);p,_,_=m.forward(x,base,mask)
        kwargs=dict(oldlog=np.log(p[np.arange(4),a])+.5,advantages=np.array([1.,-1.,.5,-.5]))
        _,g=m.loss(x,base,mask,a,ret,**kwargs)
        for key,param in m.p.items():
            for index in [0,param.size//2]:
                old=param.flat[index];eps=1e-5;param.flat[index]=old+eps;plus=m.loss(x,base,mask,a,ret,**kwargs)[0]['loss']
                param.flat[index]=old-eps;minus=m.loss(x,base,mask,a,ret,**kwargs)[0]['loss'];param.flat[index]=old
                self.assertAlmostEqual((plus-minus)/(2*eps),g[key].flat[index],delta=2e-6)
    def test_separate_critic_gradients_and_actor_isolation(self):
        rng=np.random.default_rng(43);m=Model(3,(8,6),separate_critic=True);m.p={k:v.astype('f8') for k,v in m.p.items()}
        x=rng.normal(size=(4,256));base=rng.normal(size=(4,14));mask=np.ones((4,14),bool);a=np.array([0,1,2,3]);ret=rng.random(4)
        p,_,_=m.forward(x,base,mask);kwargs=dict(oldlog=np.log(p[np.arange(4),a]),advantages=np.zeros(4),entropy=0.)
        _,g=m.loss(x,base,mask,a,ret,**kwargs)
        for key in ['w1','b1','w2','b2','wp','bp']:np.testing.assert_array_equal(g[key],np.zeros_like(g[key]))
        self.assertGreater(float(np.abs(g['cw1']).sum()),0.)
        for key in m.p:
            param=m.p[key];index=param.size//2;old=param.flat[index];eps=1e-5
            param.flat[index]=old+eps;plus=m.loss(x,base,mask,a,ret,**kwargs)[0]['loss']
            param.flat[index]=old-eps;minus=m.loss(x,base,mask,a,ret,**kwargs)[0]['loss'];param.flat[index]=old
            self.assertAlmostEqual((plus-minus)/(2*eps),g[key].flat[index],delta=2e-6)
    def test_widen_preserves_policy_and_breaks_gradient_symmetry(self):
        from widen import widen
        rng=np.random.default_rng(17);m=Model(7,(8,6));m.temperature=.2
        m.p['wp'][:]=rng.normal(0,.2,m.p['wp'].shape)
        x=rng.random((32,256),dtype='f4');base=rng.normal(0,1,(32,14)).astype('f4');mask=np.ones((32,14),bool)
        p,v,_=m.forward(x,base,mask);wide=widen(m);p2,v2,_=wide.forward(x,base,mask)
        np.testing.assert_allclose(p,p2,atol=2e-6);np.testing.assert_allclose(v,v2,atol=2e-6)
        self.assertFalse(np.array_equal(wide.p['wp'][:,:6],wide.p['wp'][:,6:]))
        self.assertEqual(wide.p['w1'].shape,(16,256));self.assertEqual(wide.p['w2'].shape,(12,16))
    def test_paired_return_gradients_and_no_environment_mutation(self):
        from policy_iteration import regression
        rng=np.random.default_rng(4);model=Model(8,(8,6));model.p={k:v.astype('f8') for k,v in model.p.items()}
        x=rng.normal(size=(3,256));base=np.zeros((3,14));mask=np.ones((3,14),bool);mask[:,10:]=False
        teacher=np.array([0,1,2]);q=rng.random((3,14));q[:,10:]=np.nan
        loss,grads=regression(model,x,base,mask,teacher,q)
        for name,param in model.p.items():
            for flat in [0,param.size//2,param.size-1]:
                original=param.flat[flat];eps=1e-5;param.flat[flat]=original+eps;plus=regression(model,x,base,mask,teacher,q)[0]
                param.flat[flat]=original-eps;minus=regression(model,x,base,mask,teacher,q)[0];param.flat[flat]=original
                self.assertAlmostEqual((plus-minus)/(2*eps),grads[name].flat[flat],delta=2e-6)
        with Bridge() as env:
            frames=env.call(op='init',envs=2,seed=87,players=[2,4],expert_only=True)['frames'];before=env.call(op='frames')
            first=env.call(op='targets');self.assertEqual(before,env.call(op='frames'));self.assertEqual(first,env.call(op='targets'))
            for f,row in zip(frames,first['targets']):
                for legal,value in zip(f['features']['mask'],row):
                    if value is not None:self.assertTrue(legal);self.assertGreaterEqual(value,0.);self.assertLessEqual(value,1.)
    def test_gradients_cloning_and_clipped_ppo(self):
        rng=np.random.default_rng(7);m=Model(3,(8,6));m.temperature=.7;m.p={k:v.astype('f8') for k,v in m.p.items()};m.p['wp']=rng.normal(0,.02,m.p['wp'].shape)
        x=rng.normal(size=(5,256));base=rng.normal(size=(5,14));mask=np.ones((5,14),bool);mask[:,11:]=False;actions=np.array([0,1,3,6,7]);returns=rng.normal(size=5)
        for ppo in [False,True]:
            kwargs={}
            if ppo:
                prob,_,_=m.forward(x,base,mask);old=np.log(prob[np.arange(5),actions])+np.array([-.5,.5,0.,0.,0.]);kwargs=dict(oldlog=old,advantages=np.array([1.,-1.,1.,-1.,.5]))
            _,grads=m.loss(x,base,mask,actions,returns,**kwargs)
            for name in m.p:
                param=m.p[name]
                for flat in [0,param.size//2,param.size-1]:
                    original=param.flat[flat];eps=1e-5;param.flat[flat]=original+eps;plus=m.loss(x,base,mask,actions,returns,**kwargs)[0]['loss'];param.flat[flat]=original-eps;minus=m.loss(x,base,mask,actions,returns,**kwargs)[0]['loss'];param.flat[flat]=original
                    self.assertAlmostEqual((plus-minus)/(2*eps),grads[name].flat[flat],delta=2e-6,msg=(name,ppo,flat))
    def test_gae_terminal_mask_and_potential_telescoping(self):
        rewards=np.array([[.2],[.5-.3],[.9]],dtype='f4');done=np.array([[0],[1],[1]],dtype='f4');values=np.zeros_like(rewards)
        _,returns=gae(rewards,done,values,np.array([999.],dtype='f4'),lam=1.)
        np.testing.assert_allclose(returns[:,0],[.4,.2,.9],atol=1e-6)
    def test_environment_rewards_telescope_to_terminal_share(self):
        with Bridge() as bridge:
            frames=bridge.call(op='init',envs=4,seed=721,players=[2,3,4,5])['frames']
            initial=np.array([f['potential'] for f in frames]);totals=np.zeros(4);completed=0
            for _ in range(400):
                result=bridge.call(op='step',actions=[f['features']['teacher'] for f in frames]);totals+=result['reward']
                for i,done in enumerate(result['done']):
                    if done:
                        episode=next(c for c in result['completed'] if c['episode']==frames[i]['episode'])
                        self.assertAlmostEqual(totals[i],episode['win']-1./episode['players']-initial[i],delta=2e-6)
                        totals[i]=0.;initial[i]=result['frames'][i]['potential'];completed+=1
                frames=result['frames']
                if completed>=12:break
            self.assertGreaterEqual(completed,12)
    def test_snapshots_native_parity_and_environment_atomicity(self):
        with tempfile.TemporaryDirectory() as directory,Bridge() as bridge:
            directory=Path(directory);frames=bridge.call(op='init',envs=4,seed=1,players=[2,3,4,5],opponent_fraction=.5)['frames'];x,base,mask,a=arrays(frames)
            m=Model(12,(8,6));m.prior_scale=.3;rng=np.random.default_rng(4);m.p['wp'][:]=rng.normal(0,.02,m.p['wp'].shape)
            modelpath=directory/'net.json';m.export(modelpath,'parity-test');native=bridge.call(op='infer',path=str(modelpath),features=[f['features'] for f in frames])
            p,v,_=m.forward(x,base,mask)
            for i,result in enumerate(native):
                logits=base[i]*m.prior_scale+np.tanh(np.tanh(x[i]@m.p['w1'].T+m.p['b1'])@m.p['w2'].T+m.p['b2'])@m.p['wp'].T+m.p['bp'];legal=mask[i]
                np.testing.assert_allclose(np.array(result['logits'])[legal],logits[legal],atol=2e-5);self.assertAlmostEqual(result['value'],float(v[i]),delta=1e-5);self.assertEqual(result['action'],int(p[i].argmax()))
            broken=json.loads(json.dumps(frames[0]['features']));broken['x'].pop()
            with self.assertRaises(ValueError):bridge.call(op='infer',path=str(modelpath),features=[broken])
            m.split_critic();_,grad=m.loss(x,base,mask,a,np.zeros(len(x),'f4'));m.update(grad)
            splitpath=directory/'split.json';m.export(splitpath,'split-parity');native=bridge.call(op='infer',path=str(splitpath),features=[f['features'] for f in frames]);p,v,_=m.forward(x,base,mask)
            for i,result in enumerate(native):self.assertAlmostEqual(result['value'],float(v[i]),delta=1e-5);self.assertEqual(result['action'],int(p[i].argmax()))
            m.enable_gate();m.p['wg'][:]=rng.normal(0,.02,m.p['wg'].shape)
            gatedpath=directory/'gated.json';m.export(gatedpath,'gated-parity');native=bridge.call(op='infer',path=str(gatedpath),features=[f['features'] for f in frames]);p,v,_=m.forward(x,base,mask)
            for i,result in enumerate(native):self.assertAlmostEqual(result['value'],float(v[i]),delta=1e-5);self.assertEqual(result['action'],int(p[i].argmax()))
            snapshot=directory/'env.json';bridge.call(op='save',path=str(snapshot));before=bridge.call(op='frames')
            with self.assertRaises(ValueError):bridge.call(op='step',actions=[99]*4)
            self.assertEqual(before,bridge.call(op='frames'))
            after=bridge.call(op='step',actions=a.tolist());bridge.call(op='load',path=str(snapshot));self.assertEqual(after,bridge.call(op='step',actions=a.tolist()))
            bridge.call(op='opponent',path=str(modelpath))
            changed=json.loads(modelpath.read_text());changed['actor']['bias'][0]+=.1;changedpath=directory/'changed.json';changedpath.write_text(json.dumps(changed))
            with self.assertRaises(ValueError):bridge.call(op='opponent',path=str(changedpath))
            changed['id']='second-opponent';changedpath.write_text(json.dumps(changed));bridge.call(op='opponent',path=str(changedpath))
            bridge.call(op='save',path=str(snapshot));saved=json.loads(snapshot.read_text())
            self.assertEqual(saved['current_opponent'],'second-opponent')
            self.assertTrue(all(e['opponent_id'] is None for e in saved['envs'])) # Existing episodes stay pinned.
            league=bridge.call(op='league',paths=[str(modelpath),str(changedpath)])
            self.assertEqual(set(league['models']),{'parity-test','second-opponent'})
            with self.assertRaises(ValueError):bridge.call(op='league',paths=[])
            self.assertEqual(before['frames'][0]['features']['mask'],frames[0]['features']['mask'])
            gradients={k:rng.normal(0,.1,v.shape).astype('f4') for k,v in m.p.items()};m.update(gradients)
            own=directory/'model.npz';m.save(own,rng,{'test':1});copy,restored,_=Model.load(own)
            for key in m.p:np.testing.assert_array_equal(m.p[key],copy.p[key])
            self.assertEqual(rng.random(),restored.random())
            m.update(gradients);copy.update(gradients)
            for key in m.p:np.testing.assert_array_equal(m.p[key],copy.p[key])
if __name__=='__main__':unittest.main()
