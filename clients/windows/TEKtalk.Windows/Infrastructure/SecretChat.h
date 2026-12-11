#pragma once
#include "../Data/ApiClient.h"
#include "../Domain/ClientLogic.h"
#include <iterator>
#include <wincrypt.h>
#include <filesystem>
#include <fstream>
#include <memory>
#include <vector>
#pragma comment(lib,"Crypt32.lib")

namespace tektalk {
// The API receives public keys and authenticated ciphertext only. Device state
// is persisted with Windows user-bound DPAPI before any ciphertext is sent.
class SecretChat final {
    using Object=winrt::Windows::Data::Json::JsonObject;
    using Array=winrt::Windows::Data::Json::JsonArray;
    using Value=winrt::Windows::Data::Json::JsonValue;
    using Create=void*(__cdecl*)(char const*,char const*);
    using Restore=void*(__cdecl*)(char const*);
    using Destroy=void(__cdecl*)(void*);
    using Read=char*(__cdecl*)(void*);
    using Free=void(__cdecl*)(char*);
    using Begin=char*(__cdecl*)(void*,char const*,char const*,uint64_t,char const*);
    using Accept=int32_t(__cdecl*)(void*,char const*,char const*,char const*,uint64_t,char const*);
    using Encrypt=char*(__cdecl*)(void*,char const*,uint64_t,char const*);
    using Decrypt=char*(__cdecl*)(void*,char const*);
    HMODULE module_{};void* device_{};Tokens tokens_;ApiClient api_;Object cache_;std::filesystem::path file_;
    template<class T>T symbol(char const* name) {auto value=GetProcAddress(module_,name);if(!value)throw winrt::hresult_error(E_FAIL,L"Secret Chat Core unavailable");return reinterpret_cast<T>(value);}
    winrt::hstring take(char* value) {if(!value)throw winrt::hresult_error(E_FAIL,L"Secret Chat Core rejected the operation");auto text=winrt::to_hstring(value);symbol<Free>("tektalk_string_destroy")(value);return text;}
    Object bundle() {return Object::Parse(take(symbol<Read>("tektalk_secret_public_bundle_json")(device_)));}
    static Object body(winrt::hstring const& id) {Object value;value.SetNamedValue(L"conversation_id",Value::CreateStringValue(id));return value;}
    auto post(winrt::hstring const& path,Object const& value) {return api_.Post(L"/v1/secret/"+path,value,tokens_.access_token);}
    void save() {
        Object state;state.SetNamedValue(L"core",Value::CreateStringValue(take(symbol<Read>("tektalk_secret_snapshot_json")(device_))));state.SetNamedValue(L"messages",cache_);
        auto text=winrt::to_string(state.Stringify());DATA_BLOB input{static_cast<DWORD>(text.size()),reinterpret_cast<BYTE*>(text.data())},output{};
        if(!CryptProtectData(&input,L"TEKtalk Secret Chat",nullptr,nullptr,nullptr,CRYPTPROTECT_UI_FORBIDDEN,&output))throw winrt::hresult_error(HRESULT_FROM_WIN32(GetLastError()));
        SecureZeroMemory(text.data(),text.size());auto temporary=file_;temporary+=L".tmp";
        auto handle=CreateFileW(temporary.c_str(),GENERIC_WRITE,0,nullptr,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,nullptr);
        if(handle==INVALID_HANDLE_VALUE){LocalFree(output.pbData);throw winrt::hresult_error(E_FAIL,L"Cannot persist Secret Chat state");}
        DWORD written{};bool ok=WriteFile(handle,output.pbData,output.cbData,&written,nullptr)&&written==output.cbData&&FlushFileBuffers(handle);CloseHandle(handle);LocalFree(output.pbData);
        if(!ok||!MoveFileExW(temporary.c_str(),file_.c_str(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH))throw winrt::hresult_error(E_FAIL,L"Cannot persist Secret Chat state");
    }
    winrt::Windows::Foundation::IAsyncAction publish(winrt::hstring id,Object policy) {
        auto response=co_await post(L"conversations/bundles",body(id));Array bundles;bool peer=false;
        for(auto const& item:response.GetArray()){auto b=item.GetObject();if(b.GetNamedString(L"user_id")!=tokens_.user_id)peer=true;Array suites;suites.Append(Value::CreateStringValue(b.GetNamedString(L"suite")));b.SetNamedValue(L"suites",suites);bundles.Append(b);}
        if(!peer)throw winrt::hresult_error(E_FAIL,L"Recipient must register a Secret Chat device first");
        auto c=winrt::to_string(id),kind=winrt::to_string(policy.GetNamedString(L"kind")),json=winrt::to_string(bundles.Stringify());
        auto wrapped=Array::Parse(take(symbol<Begin>("tektalk_secret_begin_epoch_json")(device_,c.c_str(),kind.c_str(),static_cast<uint64_t>(policy.GetNamedNumber(L"epoch")),json.c_str())));save();Array packets;
        for(auto const& item:wrapped){auto packet=item.GetObject();Object p;p.SetNamedValue(L"recipient_device_id",packet.GetNamedValue(L"recipient_device_id"));p.SetNamedValue(L"packet",packet);packets.Append(p);}
        auto request=body(id);request.SetNamedValue(L"epoch",policy.GetNamedValue(L"epoch"));request.SetNamedValue(L"packets",packets);co_await post(L"keys/publish",request);
    }
    winrt::Windows::Foundation::IAsyncOperation<Object> prepare(winrt::hstring id) {
        co_await Register();auto result=co_await post(L"conversations/policy",body(id));auto policy=result.GetObject();auto inbox=co_await post(L"keys/inbox",body(id));
        for(auto const& item:inbox.GetArray()) {auto p=item.GetObject();auto c=winrt::to_string(id),sender=winrt::to_string(p.GetNamedString(L"sender_device_id")),kind=winrt::to_string(policy.GetNamedString(L"kind")),packet=winrt::to_string(p.GetNamedObject(L"packet").Stringify());if(symbol<Accept>("tektalk_secret_accept_key_json")(device_,c.c_str(),sender.c_str(),kind.c_str(),static_cast<uint64_t>(p.GetNamedNumber(L"epoch")),packet.c_str())!=1)throw winrt::hresult_error(E_FAIL,L"Secret key authentication failed");}
        co_await publish(id,policy);co_return policy;
    }
public:
    explicit SecretChat(Tokens tokens):tokens_(std::move(tokens)) {
        if(!LooksLikeSnowflake(tokens_.user_id.c_str())||!LooksLikeUuid(tokens_.device_id.c_str()))throw winrt::hresult_error(E_INVALIDARG,L"Invalid Secret Chat account identity");
        module_=LoadLibraryW(L"tektalk_client_core.dll");if(!module_)throw winrt::hresult_error(E_FAIL,L"Rust Core unavailable");
        try {
            DWORD size=GetEnvironmentVariableW(L"LOCALAPPDATA",nullptr,0);if(!size)throw winrt::hresult_error(E_FAIL,L"Local application data unavailable");std::wstring local(size,L'\0');auto count=GetEnvironmentVariableW(L"LOCALAPPDATA",local.data(),size);if(!count||count>=size)throw winrt::hresult_error(E_FAIL,L"Local application data unavailable");local.resize(count);
            auto root=std::filesystem::path(local)/L"TEKtalk"/L"Secret";std::filesystem::create_directories(root);file_=root/(std::wstring(tokens_.user_id)+L"-"+std::wstring(tokens_.device_id)+L".bin");
            if(std::filesystem::exists(file_)) {
                std::ifstream input(file_,std::ios::binary);std::vector<BYTE> bytes((std::istreambuf_iterator<char>(input)),{});DATA_BLOB data{static_cast<DWORD>(bytes.size()),bytes.data()},plain{};
                if(!CryptUnprotectData(&data,nullptr,nullptr,nullptr,nullptr,CRYPTPROTECT_UI_FORBIDDEN,&plain))throw winrt::hresult_error(E_FAIL,L"Cannot decrypt Secret Chat state");
                std::string json(reinterpret_cast<char*>(plain.pbData),plain.cbData);SecureZeroMemory(plain.pbData,plain.cbData);LocalFree(plain.pbData);auto state=Object::Parse(winrt::to_hstring(json));SecureZeroMemory(json.data(),json.size());cache_=state.GetNamedObject(L"messages");auto snapshot=winrt::to_string(state.GetNamedString(L"core"));device_=symbol<Restore>("tektalk_secret_restore_json")(snapshot.c_str());SecureZeroMemory(snapshot.data(),snapshot.size());
            } else {auto user=winrt::to_string(tokens_.user_id),device=winrt::to_string(tokens_.device_id);device_=symbol<Create>("tektalk_secret_device_create")(user.c_str(),device.c_str());}
            if(!device_)throw winrt::hresult_error(E_FAIL,L"Secret Chat identity unavailable");auto b=bundle();if(b.GetNamedString(L"user_id")!=tokens_.user_id||b.GetNamedString(L"device_id")!=tokens_.device_id)throw winrt::hresult_error(E_FAIL,L"Secret identity mismatch");save();
        } catch(...) {if(device_)symbol<Destroy>("tektalk_secret_device_destroy")(device_);FreeLibrary(module_);throw;}
    }
    ~SecretChat(){if(device_)symbol<Destroy>("tektalk_secret_device_destroy")(device_);if(module_)FreeLibrary(module_);}
    SecretChat(SecretChat const&)=delete;
    winrt::Windows::Foundation::IAsyncAction Register(){auto b=bundle();b.SetNamedValue(L"suite",b.GetNamedArray(L"suites").GetAt(0));co_await post(L"devices/register",b);}
    winrt::Windows::Foundation::IAsyncAction Enable(winrt::hstring id,winrt::hstring kind,Array members){co_await Register();auto request=body(id);request.SetNamedValue(L"kind",Value::CreateStringValue(kind));request.SetNamedValue(L"member_ids",members);auto response=co_await post(L"conversations/enable",request);co_await publish(id,response.GetObject());}
    winrt::Windows::Foundation::IAsyncOperation<Array> History(winrt::hstring id){co_await prepare(id);auto response=co_await post(L"messages/history",body(id));Array rows;
        for(auto const& item:response.GetArray()){auto row=item.GetObject();auto key=row.GetNamedString(L"client_message_id"),wire=row.Stringify();winrt::hstring text;
            if(cache_.HasKey(key)){auto saved=cache_.GetNamedObject(key);if(saved.GetNamedString(L"wire")!=wire)throw winrt::hresult_error(E_FAIL,L"Stored ciphertext changed");text=saved.GetNamedString(L"body");}
            else {auto json=winrt::to_string(wire);text=take(symbol<Decrypt>("tektalk_secret_decrypt_json")(device_,json.c_str()));Object saved;saved.SetNamedValue(L"wire",Value::CreateStringValue(wire));saved.SetNamedValue(L"body",Value::CreateStringValue(text));cache_.SetNamedValue(key,saved);save();}
            row.SetNamedValue(L"body",Value::CreateStringValue(text));rows.Append(row);
        }co_return rows;
    }
    winrt::Windows::Foundation::IAsyncOperation<Object> Send(winrt::hstring id,winrt::hstring text){auto policy=co_await prepare(id);auto c=winrt::to_string(id),plain=winrt::to_string(text);auto request=Object::Parse(take(symbol<Encrypt>("tektalk_secret_encrypt_json")(device_,c.c_str(),static_cast<uint64_t>(policy.GetNamedNumber(L"epoch")),plain.c_str())));save();request.SetNamedValue(L"client_message_id",Value::CreateStringValue(winrt::to_hstring(winrt::Windows::Foundation::GuidHelper::CreateNewGuid())));auto response=co_await post(L"messages/send",request);auto row=response.GetObject().GetNamedObject(L"message");Object entry;entry.SetNamedValue(L"wire",Value::CreateStringValue(row.Stringify()));entry.SetNamedValue(L"body",Value::CreateStringValue(text));cache_.SetNamedValue(row.GetNamedString(L"client_message_id"),entry);save();row.SetNamedValue(L"body",Value::CreateStringValue(text));co_return row;}
};
}
