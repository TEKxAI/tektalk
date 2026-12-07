// Crypto stays in this browser. Only public bundles, wrapped keys and ciphertext
// cross the API. This module uses the identical Rust Secret Chat Core as mobile.
let runtime;
const loadCore = () => runtime ||= import('./core/tektalk_client_core.js').then(async module => { await module.default(); return module; });
const encode = new TextEncoder(), decode = new TextDecoder();
const wireJSON = text => JSON.parse(text.replace(/"(id|message_id)"\s*:\s*(-?\d+)/g, '"$1":"$2"'));
async function database() {
  return new Promise((resolve,reject) => {
    const request = indexedDB.open('tektalk-secret-v1',1);
    request.onupgradeneeded = () => request.result.createObjectStore('state');
    request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error);
  });
}
async function get(db, key) {
  return new Promise((resolve,reject) => { const request=db.transaction('state').objectStore('state').get(key); request.onsuccess=()=>resolve(request.result);request.onerror=()=>reject(request.error); });
}
async function put(db, key, value) {
  return new Promise((resolve,reject) => {const tx=db.transaction('state','readwrite');tx.objectStore('state').put(value,key);tx.oncomplete=resolve;tx.onerror=()=>reject(tx.error);tx.onabort=()=>reject(tx.error || new Error('Secret state write aborted'));});
}
export class WebSecret {
  static async open(tokens, base) {
    if(!navigator.locks)throw new Error('Secret Chat requires browser Web Locks support');
    return navigator.locks.request('tektalk-secret:'+tokens.user_id+':'+tokens.device_id,()=>this.openLocked(tokens,base));
  }
  static async openLocked(tokens, base) {
    const {BrowserSecret}=await loadCore(), db=await database();
    const account=tokens.user_id.toLowerCase()+':'+tokens.device_id.toLowerCase();
    let key=await get(db,account+':key'); const saved=await get(db,account+':state');
    if (!key) {
      if (saved) throw new Error('Secret Chat encryption key is unavailable');
      key=await crypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt']);
      await put(db,account+':key',key);
    }
    let state;
    if(saved) state=JSON.parse(decode.decode(await crypto.subtle.decrypt({name:'AES-GCM',iv:saved.iv,additionalData:encode.encode(account)},key,saved.ciphertext)));
    const core=new BrowserSecret(tokens.user_id.toLowerCase(),tokens.device_id.toLowerCase(),state?.core);
    const bundle=JSON.parse(core.bundle());
    if(bundle.user_id!==tokens.user_id.toLowerCase() || bundle.device_id!==tokens.device_id.toLowerCase()) {core.free();throw new Error('Secret identity belongs to another device');}
    const instance=new WebSecret();Object.assign(instance,{core,db,key,account,tokens,base,cache:new Map(state?.messages||[]),queue:Promise.resolve(),closed:false});
    try {await instance.save();await instance.register();return instance;}catch(error){core.free();db.close();throw error;}
  }
  close() {this.closed=true;this.queue.finally(()=>{this.core.free();this.db.close();}).catch(()=>{});}
  run(task) {
    const next=this.queue.then(()=>navigator.locks.request('tektalk-secret:'+this.tokens.user_id+':'+this.tokens.device_id,async()=>{
      if(this.closed)throw new Error('Session closed');
      const saved=await get(this.db,this.account+':state');
      if(!saved)throw new Error('Secret Chat state is unavailable');
      const state=JSON.parse(decode.decode(await crypto.subtle.decrypt({name:'AES-GCM',iv:saved.iv,additionalData:encode.encode(this.account)},this.key,saved.ciphertext)));
      const {BrowserSecret}=await loadCore();const restored=new BrowserSecret(this.tokens.user_id,this.tokens.device_id,state.core);
      const b=JSON.parse(restored.bundle());if(b.user_id!==this.tokens.user_id||b.device_id!==this.tokens.device_id){restored.free();throw new Error('Secret identity mismatch');}
      this.core.free();this.core=restored;this.cache=new Map(state.messages);return task();
    }));this.queue=next.catch(()=>{});return next;
  }
  async post(path, body) {
    if(this.closed)throw new Error('Session closed');
    const response=await fetch(this.base+'/v1/secret/'+path,{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+this.tokens.access_token},body:JSON.stringify(body)});
    const text=await response.text();if(this.closed)throw new Error('Session closed');
    if(!response.ok)throw new Error(JSON.parse(text).message || 'Secret Chat request failed');return wireJSON(text);
  }
  async save() {
    const iv=crypto.getRandomValues(new Uint8Array(12));
    const bytes=encode.encode(JSON.stringify({core:this.core.snapshot(),messages:[...this.cache]}));
    try {const ciphertext=await crypto.subtle.encrypt({name:'AES-GCM',iv,additionalData:encode.encode(this.account)},this.key,bytes);await put(this.db,this.account+':state',{iv,ciphertext});}finally{bytes.fill(0);}
  }
  async register() {
    const b=JSON.parse(this.core.bundle());
    await this.post('devices/register',{suite:b.suites[0],x25519_public:b.x25519_public,ml_kem_768_public:b.ml_kem_768_public});
  }
  async publish(id,policy) {
    const bundles=await this.post('conversations/bundles',{conversation_id:id});
    if(!bundles.some(b=>b.user_id!==this.tokens.user_id))throw new Error('A recipient must register a Secret Chat device first');
    const packets=JSON.parse(this.core.begin(id,policy.kind,BigInt(policy.epoch),JSON.stringify(bundles.map(b=>({...b,suites:[b.suite]})))));
    await this.save();await this.post('keys/publish',{conversation_id:id,epoch:policy.epoch,packets:packets.map(packet=>({recipient_device_id:packet.recipient_device_id,packet}))});
  }
  async prepare(id) {
    await this.register();const policy=await this.post('conversations/policy',{conversation_id:id});
    const packets=await this.post('keys/inbox',{conversation_id:id});
    for(const p of packets)this.core.accept(id,p.sender_device_id,policy.kind,BigInt(p.epoch),JSON.stringify(p.packet));
    await this.publish(id,policy);return policy;
  }
  enable(id,kind,members) {return this.run(async()=>{await this.register();const policy=await this.post('conversations/enable',{conversation_id:id,kind,member_ids:members});await this.publish(id,policy);return policy;});}
  history(id) {return this.run(async()=>{
    await this.prepare(id);const rows=await this.post('messages/history',{conversation_id:id});const result=[];
    for(const row of rows){
      const key=row.client_message_id, wire=JSON.stringify(row);let entry=this.cache.get(key);
      if(entry && entry.wire!==wire)throw new Error('Stored ciphertext changed');
      if(!entry){const body=this.core.decrypt(JSON.stringify({conversation_id:id,epoch:row.epoch,generation:row.generation,sender_device_id:row.sender_device_id,counter:row.counter,nonce:row.nonce,ciphertext:row.ciphertext}));entry={wire,body};this.cache.set(key,entry);await this.save();}
      result.push({...row,body:entry.body});
    }return result;
  });}
  send(id,text) {return this.run(async()=>{
    const policy=await this.prepare(id);const wire=JSON.parse(this.core.encrypt(id,BigInt(policy.epoch),text));await this.save();
    const response=await this.post('messages/send',{...wire,client_message_id:crypto.randomUUID()});
    this.cache.set(response.message.client_message_id,{wire:JSON.stringify(response.message),body:text});await this.save();
    return {message:{...response.message,body:text}};
  });}
}
