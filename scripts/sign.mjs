// Generate a Minisign-compatible prehashed signature for the reviewed runtime lock.
import {createHash, createPrivateKey, createPublicKey, sign} from 'node:crypto';
import {readFileSync, writeFileSync, readdirSync} from 'node:fs';
import {resolve} from 'node:path';
const [keyPath, dir, tag]=process.argv.slice(2);
if (!/^v\d+\.\d+\.\d+$/.test(tag)) throw Error('Expected a version tag');
const privateKey=createPrivateKey(readFileSync(keyPath));
if (privateKey.asymmetricKeyType !== 'ed25519') throw Error('Expected an Ed25519 key');
const pub=createPublicKey(privateKey).export({type:'spki',format:'der'}).subarray(-32);
const hash=(alg,input)=>createHash(alg).update(input).digest();
const id=hash('sha256',pub).subarray(0,8);
const entries=readdirSync(dir).sort().map(target=>{
 const files=readdirSync(resolve(dir,target));
 if(files.length!==1 || !/^(libtiktools_js\.(so|dylib)|tiktools_js\.dll)$/.test(files[0])) throw Error('Unexpected build output');
 const file=files[0];
 const data=readFileSync(resolve(dir,target,file));
 const asset=target+'-'+file;
 writeFileSync(asset,data,{flag:'wx'});
 return [target,asset,hash('sha256',data).toString('hex')].join(' ');
});
const lock=Buffer.from([tag,...entries,''].join('\n'));
const sig=sign(null,hash('blake2b512',lock),privateKey);
const comment='TikTools JS runtime '+tag+' ABI 1';
const globalSig=sign(null,Buffer.concat([sig,Buffer.from(comment)]),privateKey);
const encode=(header,data)=>Buffer.concat([Buffer.from(header),id,data]).toString('base64');
writeFileSync('runtimes.lock',lock);
writeFileSync('runtimes.lock.minisig',['untrusted comment: signature from TikTools JS runtime',encode('ED',sig),'trusted comment: '+comment,globalSig.toString('base64'),''].join('\n'));
writeFileSync('runtime.pub',encode('Ed',pub)+'\n');
