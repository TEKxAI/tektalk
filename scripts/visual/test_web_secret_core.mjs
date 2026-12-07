import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import init,{BrowserSecret} from '../../clients/web/core/tektalk_client_core.js';
await init({module_or_path:await readFile(new URL('../../clients/web/core/tektalk_client_core_bg.wasm',import.meta.url))});
const alice=new BrowserSecret(crypto.randomUUID(),crypto.randomUUID()),bob=new BrowserSecret(crypto.randomUUID(),crypto.randomUUID()),secondDevice=new BrowserSecret(JSON.parse(bob.bundle()).user_id,crypto.randomUUID());
const devices=[alice,bob,secondDevice],conversation=crypto.randomUUID();
const bundles=JSON.stringify(devices.map(d=>JSON.parse(d.bundle())));
const sender=JSON.parse(alice.bundle()).device_id;
const packets=JSON.parse(alice.begin(conversation,'group',1n,bundles));
assert.equal(packets.length,3);
for(const recipient of [bob,secondDevice]){
 const packet=packets.find(p=>p.recipient_device_id===JSON.parse(recipient.bundle()).device_id);
 recipient.accept(conversation,sender,'group',1n,JSON.stringify(packet));
}
const message=alice.encrypt(conversation,1n,'Browser WASM → every recipient device');
const tampered=JSON.parse(message);tampered.ciphertext[0]^=1;
assert.throws(()=>bob.decrypt(JSON.stringify(tampered)));
assert.equal(bob.decrypt(message),'Browser WASM → every recipient device');
assert.equal(secondDevice.decrypt(message),'Browser WASM → every recipient device');
assert.throws(()=>bob.decrypt(message),'replay must fail');
const restored=new BrowserSecret(JSON.parse(bob.bundle()).user_id,JSON.parse(bob.bundle()).device_id,bob.snapshot());
assert.throws(()=>restored.decrypt(message),'snapshot restore must retain replay guard');
const next=alice.encrypt(conversation,1n,'after restart');
assert.equal(restored.decrypt(next),'after restart');
for(const d of [...devices,restored])d.free();
console.log('Web WASM Core: multi-device group, authenticated decrypt, tamper rejection and persisted replay guard passed');
