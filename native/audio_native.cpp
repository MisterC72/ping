#define NOMINMAX
#include <windows.h>
#include <audioclient.h>
#include <audiopolicy.h>
#include <endpointvolume.h>
#include <mmdeviceapi.h>
#include <functiondiscoverykeys_devpkey.h>
#include <propvarutil.h>
#include <propsys.h>
#include <roapi.h>
#include <winstring.h>
#include <winver.h>
#include <algorithm>
#include <map>
#include <mutex>
#include <string>
#include <vector>

// ---------------------------------------------------------------------------
// Undocumented per-application endpoint routing interface (Windows 10 21H2+).
// ---------------------------------------------------------------------------
struct IAudioPolicyConfig21H2;
struct IAudioPolicyConfig21H2Vtbl {
    void* base[3];
    void* unused[22];
    HRESULT (STDMETHODCALLTYPE *SetPersistedDefaultAudioEndpoint)(IAudioPolicyConfig21H2*, DWORD, int, int, HSTRING);
    HRESULT (STDMETHODCALLTYPE *GetPersistedDefaultAudioEndpoint)(IAudioPolicyConfig21H2*, DWORD, int, int, HSTRING*);
    HRESULT (STDMETHODCALLTYPE *ClearAllPersistedApplicationDefaultEndpoints)(IAudioPolicyConfig21H2*);
};
struct IAudioPolicyConfig21H2 { const IAudioPolicyConfig21H2Vtbl* lpVtbl; };

struct DeviceInfo {
    wchar_t* id;
    wchar_t* name;
    unsigned char is_capture;
    unsigned char is_default;
};

struct SessionInfo {
    unsigned long process_id;
    wchar_t* exe;
    wchar_t* name;
    wchar_t* device_id;
};

static const wchar_t* kPrefix = L"\\\\?\\SWD#MMDEVAPI#";
static const wchar_t* kSuffix = L"#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

template <class T> static void safe_release(T*& value) {
    if (value) {
        value->Release();
        value = nullptr;
    }
}

static wchar_t* copy_string(const wchar_t* value) {
    if (!value) return nullptr;
    size_t n = wcslen(value);
    wchar_t* result = (wchar_t*)CoTaskMemAlloc((n + 1) * sizeof(wchar_t));
    if (result) wcscpy_s(result, n + 1, value);
    return result;
}

static HRESULT ensure_com() {
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (hr == RPC_E_CHANGED_MODE) return S_OK;
    return hr;
}

static std::wstring error_message(const wchar_t* prefix, HRESULT hr) {
    wchar_t buffer[160];
    swprintf_s(buffer, L"%s (0x%08lX)", prefix, (unsigned long)hr);
    return buffer;
}

static void set_error(wchar_t** error, const wchar_t* prefix, HRESULT hr) {
    if (error) *error = copy_string(error_message(prefix, hr).c_str());
}

// ---------------------------------------------------------------------------
// Process identity (exe name + friendly FileDescription), cached by image path.
// ---------------------------------------------------------------------------
struct ProcessIdentity {
    std::wstring exe;
    std::wstring friendly;
};

static std::mutex g_name_mutex;
static std::map<std::wstring, std::wstring> g_description_cache;

static std::wstring file_description(const std::wstring& path) {
    {
        std::lock_guard<std::mutex> lock(g_name_mutex);
        auto found = g_description_cache.find(path);
        if (found != g_description_cache.end()) return found->second;
    }
    std::wstring result;
    DWORD handle = 0;
    DWORD size = GetFileVersionInfoSizeW(path.c_str(), &handle);
    if (size > 0) {
        std::vector<BYTE> data(size);
        if (GetFileVersionInfoW(path.c_str(), 0, size, data.data())) {
            struct LangCodePage { WORD language; WORD code_page; };
            LangCodePage* translate = nullptr;
            UINT length = 0;
            if (VerQueryValueW(data.data(), L"\\VarFileInfo\\Translation", (LPVOID*)&translate, &length) &&
                translate && length >= sizeof(LangCodePage)) {
                wchar_t key[80];
                swprintf_s(key, L"\\StringFileInfo\\%04x%04x\\FileDescription", translate[0].language, translate[0].code_page);
                wchar_t* description = nullptr;
                UINT description_length = 0;
                if (VerQueryValueW(data.data(), key, (LPVOID*)&description, &description_length) &&
                    description && description_length > 1) {
                    result.assign(description);
                }
            }
        }
    }
    while (!result.empty() && iswspace(result.back())) result.pop_back();
    std::lock_guard<std::mutex> lock(g_name_mutex);
    g_description_cache[path] = result;
    return result;
}

static ProcessIdentity process_identity(DWORD id) {
    ProcessIdentity identity;
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id);
    if (process) {
        wchar_t path[MAX_PATH * 2];
        DWORD size = ARRAYSIZE(path);
        if (QueryFullProcessImageNameW(process, 0, path, &size)) {
            std::wstring full(path, size);
            size_t slash = full.find_last_of(L"\\/");
            identity.exe = slash == std::wstring::npos ? full : full.substr(slash + 1);
            identity.friendly = file_description(full);
        }
        CloseHandle(process);
    }
    if (identity.exe.empty()) identity.exe = L"Process " + std::to_wstring(id);
    if (identity.friendly.empty()) {
        identity.friendly = identity.exe;
        size_t dot = identity.friendly.rfind(L'.');
        if (dot != std::wstring::npos && dot > 0) identity.friendly.erase(dot);
    }
    return identity;
}

// ---------------------------------------------------------------------------
// Routing policy & enumerator helpers (cached for low overhead).
// ---------------------------------------------------------------------------
typedef HRESULT (WINAPI *RoGetActivationFactoryFn)(HSTRING, REFIID, void**);

static RoGetActivationFactoryFn get_ro_activate() {
    static RoGetActivationFactoryFn cached = []() -> RoGetActivationFactoryFn {
        HMODULE combase = GetModuleHandleW(L"combase.dll");
        if (!combase) combase = LoadLibraryW(L"combase.dll");
        if (!combase) return nullptr;
        return (RoGetActivationFactoryFn)GetProcAddress(combase, "RoGetActivationFactory");
    }();
    return cached;
}

static HRESULT get_policy(IAudioPolicyConfig21H2** policy) {
    *policy = nullptr;
    RoGetActivationFactoryFn activate = get_ro_activate();
    if (!activate) return E_FAIL;
    HSTRING name = nullptr;
    const wchar_t* class_name = L"Windows.Media.Internal.AudioPolicyConfig";
    HRESULT hr = WindowsCreateString(class_name, (UINT32)wcslen(class_name), &name);
    if (FAILED(hr)) return hr;
    GUID iid = {0xab3d4648, 0xe242, 0x459f, {0xb0, 0x2f, 0x54, 0x1c, 0x70, 0x30, 0x63, 0x24}};
    hr = activate(name, iid, (void**)policy);
    WindowsDeleteString(name);
    return hr;
}

static std::mutex g_enumerator_mutex;
static IMMDeviceEnumerator* g_enumerator = nullptr;

static HRESULT get_enumerator(IMMDeviceEnumerator** enumerator_out) {
    std::lock_guard<std::mutex> lock(g_enumerator_mutex);
    if (!g_enumerator) {
        HRESULT hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&g_enumerator));
        if (FAILED(hr)) return hr;
    }
    g_enumerator->AddRef();
    *enumerator_out = g_enumerator;
    return S_OK;
}

static HRESULT get_route(IAudioPolicyConfig21H2* policy, DWORD process, std::wstring* id) {
    id->clear();
    HSTRING route = nullptr;
    HRESULT hr = policy->lpVtbl->GetPersistedDefaultAudioEndpoint(policy, process, 0, 1, &route);
    if (FAILED(hr)) return hr;
    if (route) {
        UINT32 length = 0;
        const wchar_t* value = WindowsGetStringRawBuffer(route, &length);
        if (value) id->assign(value, length);
        WindowsDeleteString(route);
    }
    return S_OK;
}

static void release_policy(IAudioPolicyConfig21H2* policy) {
    if (policy && policy->lpVtbl && policy->lpVtbl->base[2]) {
        ((unsigned long (STDMETHODCALLTYPE*)(IAudioPolicyConfig21H2*))policy->lpVtbl->base[2])(policy);
    }
}

static std::wstring default_endpoint_id(IMMDeviceEnumerator* enumerator, EDataFlow flow) {
    std::wstring result;
    IMMDevice* device = nullptr;
    if (SUCCEEDED(enumerator->GetDefaultAudioEndpoint(flow, eConsole, &device))) {
        LPWSTR id = nullptr;
        if (SUCCEEDED(device->GetId(&id)) && id) {
            result = id;
            CoTaskMemFree(id);
        }
        device->Release();
    }
    return result;
}

static HRESULT open_device(const wchar_t* device_id, IMMDevice** device) {
    *device = nullptr;
    IMMDeviceEnumerator* enumerator = nullptr;
    HRESULT hr = get_enumerator(&enumerator);
    if (FAILED(hr)) return hr;
    hr = enumerator->GetDevice(device_id, device);
    enumerator->Release();
    return hr;
}

struct CachedSession {
    DWORD pid;
    IAudioMeterInformation* meter;
    ISimpleAudioVolume* volume;
};

struct CachedDevice {
    std::wstring id;
    IAudioMeterInformation* meter;
};

static std::mutex g_cache_mutex;
static std::vector<CachedSession> g_cache_sessions;
static std::vector<CachedDevice> g_cache_devices;
static IAudioClient* g_monitor_client = nullptr;
static IAudioCaptureClient* g_monitor_capture = nullptr;
static std::wstring g_monitor_id;

static void cache_clear_locked() {
    for (auto& session : g_cache_sessions) {
        safe_release(session.meter);
        safe_release(session.volume);
    }
    for (auto& device : g_cache_devices) safe_release(device.meter);
    g_cache_sessions.clear();
    g_cache_devices.clear();
}

static void monitor_stop_locked() {
    if (g_monitor_client) g_monitor_client->Stop();
    safe_release(g_monitor_capture);
    safe_release(g_monitor_client);
    g_monitor_id.clear();
}

static void drain_monitor_locked() {
    if (!g_monitor_capture) return;
    UINT32 packet = 0;
    for (int guard = 0; guard < 64; ++guard) {
        if (FAILED(g_monitor_capture->GetNextPacketSize(&packet)) || packet == 0) break;
        BYTE* data = nullptr;
        UINT32 frames = 0;
        DWORD flags = 0;
        if (FAILED(g_monitor_capture->GetBuffer(&data, &frames, &flags, nullptr, nullptr))) break;
        g_monitor_capture->ReleaseBuffer(frames);
    }
}

static void enumerate_endpoints(
    IMMDeviceEnumerator* enumerator,
    EDataFlow flow,
    IAudioPolicyConfig21H2* policy,
    std::vector<DeviceInfo>& device_list,
    std::vector<SessionInfo>& session_list,
    bool rebuild_cache
) {
    const unsigned char is_capture = flow == eCapture ? 1 : 0;
    const std::wstring default_id = default_endpoint_id(enumerator, flow);
    IMMDeviceCollection* collection = nullptr;
    if (FAILED(enumerator->EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE, &collection))) return;
    UINT count = 0;
    collection->GetCount(&count);
    for (UINT i = 0; i < count; ++i) {
        IMMDevice* device = nullptr;
        if (FAILED(collection->Item(i, &device))) continue;
        LPWSTR raw_id = nullptr;
        if (FAILED(device->GetId(&raw_id))) {
            device->Release();
            continue;
        }
        std::wstring id(raw_id);
        CoTaskMemFree(raw_id);

        if (rebuild_cache) {
            CachedDevice cached{id, nullptr};
            device->Activate(__uuidof(IAudioMeterInformation), CLSCTX_ALL, nullptr, (void**)&cached.meter);
            g_cache_devices.push_back(cached);
        }

        IPropertyStore* properties = nullptr;
        std::wstring name = id;
        if (SUCCEEDED(device->OpenPropertyStore(STGM_READ, &properties))) {
            PROPVARIANT value;
            PropVariantInit(&value);
            if (SUCCEEDED(properties->GetValue(PKEY_Device_FriendlyName, &value))) {
                if (value.vt == VT_LPWSTR && value.pwszVal) name = value.pwszVal;
                PropVariantClear(&value);
            }
            properties->Release();
        }
        device_list.push_back({
            copy_string(id.c_str()),
            copy_string(name.c_str()),
            is_capture,
            (unsigned char)(id == default_id ? 1 : 0)
        });

        if (!is_capture && policy) {
            IAudioSessionManager2* manager = nullptr;
            if (SUCCEEDED(device->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, (void**)&manager))) {
                IAudioSessionEnumerator* sessions = nullptr;
                if (SUCCEEDED(manager->GetSessionEnumerator(&sessions))) {
                    int session_count = 0;
                    if (SUCCEEDED(sessions->GetCount(&session_count))) {
                        for (int j = 0; j < session_count; ++j) {
                            IAudioSessionControl* control = nullptr;
                            if (FAILED(sessions->GetSession(j, &control))) continue;
                            IAudioSessionControl2* control2 = nullptr;
                            if (FAILED(control->QueryInterface(__uuidof(IAudioSessionControl2), (void**)&control2))) {
                                control->Release();
                                continue;
                            }
                            DWORD process = 0;
                            if (FAILED(control2->GetProcessId(&process)) || process == 0) {
                                control2->Release();
                                control->Release();
                                continue;
                            }
                            if (rebuild_cache) {
                                CachedSession cached{process, nullptr, nullptr};
                                control->QueryInterface(__uuidof(IAudioMeterInformation), (void**)&cached.meter);
                                control->QueryInterface(__uuidof(ISimpleAudioVolume), (void**)&cached.volume);
                                g_cache_sessions.push_back(cached);
                            }
                            ProcessIdentity identity = process_identity(process);
                            std::wstring session_name = identity.friendly;
                            LPWSTR display = nullptr;
                            if (SUCCEEDED(control2->GetDisplayName(&display)) && display && *display && display[0] != L'@') {
                                session_name = display;
                            }
                            if (display) CoTaskMemFree(display);
                            std::wstring route;
                            get_route(policy, process, &route);
                            session_list.push_back({
                                process,
                                copy_string(identity.exe.c_str()),
                                copy_string(session_name.c_str()),
                                route.empty() ? nullptr : copy_string(route.c_str())
                            });
                            control2->Release();
                            control->Release();
                        }
                    }
                    sessions->Release();
                }
                manager->Release();
            }
        }
        device->Release();
    }
    collection->Release();
}

extern "C" {

static long audio_refresh_impl(
    DeviceInfo** devices_out,
    unsigned long* device_count_out,
    SessionInfo** sessions_out,
    unsigned long* session_count_out,
    unsigned long* cache_session_count_out,
    unsigned long* cache_device_count_out,
    bool rebuild_cache,
    wchar_t** error
) {
    if (error) *error = nullptr;
    *devices_out = nullptr;
    *device_count_out = 0;
    *sessions_out = nullptr;
    *session_count_out = 0;
    if (cache_session_count_out) *cache_session_count_out = 0;
    if (cache_device_count_out) *cache_device_count_out = 0;

    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) { set_error(error, L"Windows per-application audio routing is unavailable", hr); return hr; }

    IMMDeviceEnumerator* enumerator = nullptr;
    hr = get_enumerator(&enumerator);
    if (FAILED(hr)) {
        set_error(error, L"Could not enumerate Windows audio devices", hr);
        release_policy(policy);
        return hr;
    }

    std::vector<DeviceInfo> device_list;
    std::vector<SessionInfo> session_list;
    if (rebuild_cache) {
        std::lock_guard<std::mutex> lock(g_cache_mutex);
        cache_clear_locked();
        enumerate_endpoints(enumerator, eRender, policy, device_list, session_list, true);
        enumerate_endpoints(enumerator, eCapture, nullptr, device_list, session_list, true);
        if (cache_session_count_out) *cache_session_count_out = (unsigned long)g_cache_sessions.size();
        if (cache_device_count_out) *cache_device_count_out = (unsigned long)g_cache_devices.size();
    } else {
        enumerate_endpoints(enumerator, eRender, policy, device_list, session_list, false);
        enumerate_endpoints(enumerator, eCapture, nullptr, device_list, session_list, false);
    }

    enumerator->Release();
    release_policy(policy);

    DeviceInfo* device_array = (DeviceInfo*)CoTaskMemAlloc(std::max<size_t>(1, device_list.size()) * sizeof(DeviceInfo));
    SessionInfo* session_array = (SessionInfo*)CoTaskMemAlloc(std::max<size_t>(1, session_list.size()) * sizeof(SessionInfo));
    if (!device_array || !session_array) {
        if (device_array) CoTaskMemFree(device_array);
        if (session_array) CoTaskMemFree(session_array);
        if (error) *error = copy_string(L"Not enough memory to read audio devices.");
        return E_OUTOFMEMORY;
    }
    if (!device_list.empty()) memcpy(device_array, device_list.data(), device_list.size() * sizeof(DeviceInfo));
    if (!session_list.empty()) memcpy(session_array, session_list.data(), session_list.size() * sizeof(SessionInfo));

    *devices_out = device_array;
    *device_count_out = (unsigned long)device_list.size();
    *sessions_out = session_array;
    *session_count_out = (unsigned long)session_list.size();
    return S_OK;
}

__declspec(dllexport) long audio_refresh(
    DeviceInfo** devices_out,
    unsigned long* device_count_out,
    SessionInfo** sessions_out,
    unsigned long* session_count_out,
    wchar_t** error
) {
    return audio_refresh_impl(
        devices_out,
        device_count_out,
        sessions_out,
        session_count_out,
        nullptr,
        nullptr,
        false,
        error
    );
}

__declspec(dllexport) long audio_refresh_and_cache(
    DeviceInfo** devices_out,
    unsigned long* device_count_out,
    SessionInfo** sessions_out,
    unsigned long* session_count_out,
    unsigned long* cache_session_count_out,
    unsigned long* cache_device_count_out,
    wchar_t** error
) {
    return audio_refresh_impl(
        devices_out,
        device_count_out,
        sessions_out,
        session_count_out,
        cache_session_count_out,
        cache_device_count_out,
        true,
        error
    );
}

__declspec(dllexport) long audio_read_route(unsigned long process, wchar_t** device_id_out, wchar_t** error) {
    if (device_id_out) *device_id_out = nullptr;
    if (error) *error = nullptr;
    if (!device_id_out) return E_POINTER;

    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) { set_error(error, L"Windows per-application audio routing is unavailable", hr); return hr; }

    std::wstring id;
    hr = get_route(policy, process, &id);
    release_policy(policy);
    if (FAILED(hr)) { set_error(error, L"Could not read the persisted audio route", hr); return hr; }
    *device_id_out = id.empty() ? nullptr : copy_string(id.c_str());
    return S_OK;
}

__declspec(dllexport) long audio_route(unsigned long process, const wchar_t* id, wchar_t** error) {
    if (error) *error = nullptr;
    if (!id || !*id) {
        if (error) *error = copy_string(L"Missing audio device ID.");
        return E_INVALIDARG;
    }

    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) { set_error(error, L"Windows per-application audio routing is unavailable", hr); return hr; }

    std::wstring full(id);
    const std::wstring prefix(kPrefix);
    const std::wstring suffix(kSuffix);
    if (full.rfind(prefix, 0) != 0) full = prefix + full;
    if (full.size() < suffix.size() || full.compare(full.size() - suffix.size(), suffix.size(), suffix) != 0) full += suffix;

    HSTRING route = nullptr;
    hr = WindowsCreateString(full.c_str(), (UINT32)full.size(), &route);
    if (FAILED(hr)) {
        set_error(error, L"Could not prepare the audio route", hr);
        release_policy(policy);
        return hr;
    }

    hr = policy->lpVtbl->SetPersistedDefaultAudioEndpoint(policy, process, 0, 1, route);
    if (SUCCEEDED(hr)) hr = policy->lpVtbl->SetPersistedDefaultAudioEndpoint(policy, process, 0, 0, route);
    WindowsDeleteString(route);
    release_policy(policy);

    if (FAILED(hr)) set_error(error, L"Windows refused the route change", hr);
    return hr;
}

__declspec(dllexport) long audio_clear_route(unsigned long process, wchar_t** error) {
    if (error) *error = nullptr;
    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) { set_error(error, L"Windows per-application audio routing is unavailable", hr); return hr; }

    hr = policy->lpVtbl->SetPersistedDefaultAudioEndpoint(policy, process, 0, 1, nullptr);
    if (SUCCEEDED(hr)) hr = policy->lpVtbl->SetPersistedDefaultAudioEndpoint(policy, process, 0, 0, nullptr);
    release_policy(policy);
    if (FAILED(hr)) set_error(error, L"Windows refused to clear the route", hr);
    return hr;
}

__declspec(dllexport) long audio_set_device_volume(const wchar_t* device_id, float level, int muted, wchar_t** error) {
    if (error) *error = nullptr;
    if (!device_id || !*device_id) {
        if (error) *error = copy_string(L"Missing device ID.");
        return E_INVALIDARG;
    }
    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IMMDevice* device = nullptr;
    hr = open_device(device_id, &device);
    if (FAILED(hr)) { set_error(error, L"Could not open audio device", hr); return hr; }

    IAudioEndpointVolume* endpoint_volume = nullptr;
    hr = device->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr, (void**)&endpoint_volume);
    device->Release();
    if (FAILED(hr)) { set_error(error, L"Could not access device volume", hr); return hr; }

    float clamped = std::max(0.0f, std::min(1.0f, level));
    hr = endpoint_volume->SetMasterVolumeLevelScalar(clamped, nullptr);
    if (SUCCEEDED(hr)) hr = endpoint_volume->SetMute(muted ? TRUE : FALSE, nullptr);
    endpoint_volume->Release();
    if (FAILED(hr)) set_error(error, L"Could not set device volume", hr);
    return hr;
}

__declspec(dllexport) long audio_get_device_volume(const wchar_t* device_id, float* level, int* muted, wchar_t** error) {
    if (error) *error = nullptr;
    if (!device_id || !*device_id || !level || !muted) return E_INVALIDARG;
    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IMMDevice* device = nullptr;
    hr = open_device(device_id, &device);
    if (FAILED(hr)) { set_error(error, L"Could not open audio device", hr); return hr; }

    IAudioEndpointVolume* endpoint_volume = nullptr;
    hr = device->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr, (void**)&endpoint_volume);
    device->Release();
    if (FAILED(hr)) { set_error(error, L"Could not access device volume", hr); return hr; }

    BOOL is_muted = FALSE;
    hr = endpoint_volume->GetMasterVolumeLevelScalar(level);
    if (SUCCEEDED(hr)) hr = endpoint_volume->GetMute(&is_muted);
    *muted = is_muted ? 1 : 0;
    endpoint_volume->Release();
    if (FAILED(hr)) set_error(error, L"Could not read device volume", hr);
    return hr;
}

__declspec(dllexport) long audio_set_process_volume(unsigned long process_id, float level, int muted, wchar_t** error) {
    if (error) *error = nullptr;
    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IMMDeviceEnumerator* enumerator = nullptr;
    hr = get_enumerator(&enumerator);
    if (FAILED(hr)) { set_error(error, L"Could not create device enumerator", hr); return hr; }

    IMMDeviceCollection* collection = nullptr;
    hr = enumerator->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &collection);
    enumerator->Release();
    if (FAILED(hr)) { set_error(error, L"Could not enumerate output devices", hr); return hr; }

    float clamped = std::max(0.0f, std::min(1.0f, level));
    UINT count = 0;
    collection->GetCount(&count);
    for (UINT i = 0; i < count; ++i) {
        IMMDevice* device = nullptr;
        if (FAILED(collection->Item(i, &device))) continue;
        IAudioSessionManager2* manager = nullptr;
        if (SUCCEEDED(device->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, (void**)&manager))) {
            IAudioSessionEnumerator* sessions = nullptr;
            if (SUCCEEDED(manager->GetSessionEnumerator(&sessions))) {
                int session_count = 0;
                if (SUCCEEDED(sessions->GetCount(&session_count))) {
                    for (int j = 0; j < session_count; ++j) {
                        IAudioSessionControl* control = nullptr;
                        if (FAILED(sessions->GetSession(j, &control))) continue;
                        IAudioSessionControl2* control2 = nullptr;
                        if (SUCCEEDED(control->QueryInterface(__uuidof(IAudioSessionControl2), (void**)&control2))) {
                            DWORD pid = 0;
                            if (SUCCEEDED(control2->GetProcessId(&pid)) && pid == process_id) {
                                ISimpleAudioVolume* simple_volume = nullptr;
                                if (SUCCEEDED(control->QueryInterface(__uuidof(ISimpleAudioVolume), (void**)&simple_volume))) {
                                    simple_volume->SetMasterVolume(clamped, nullptr);
                                    simple_volume->SetMute(muted ? TRUE : FALSE, nullptr);
                                    simple_volume->Release();
                                }
                            }
                            control2->Release();
                        }
                        control->Release();
                    }
                }
                sessions->Release();
            }
            manager->Release();
        }
        device->Release();
    }
    collection->Release();
    return S_OK;
}

// ----- Cache API -----------------------------------------------------------

__declspec(dllexport) long audio_cache_rebuild(unsigned long* session_count, unsigned long* device_count, wchar_t** error) {
    if (error) *error = nullptr;
    if (session_count) *session_count = 0;
    if (device_count) *device_count = 0;
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    cache_clear_locked();

    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IMMDeviceEnumerator* enumerator = nullptr;
    hr = get_enumerator(&enumerator);
    if (FAILED(hr)) { set_error(error, L"Could not create device enumerator", hr); return hr; }

    const EDataFlow flows[2] = {eRender, eCapture};
    for (EDataFlow flow : flows) {
        IMMDeviceCollection* collection = nullptr;
        if (FAILED(enumerator->EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE, &collection))) continue;
        UINT count = 0;
        collection->GetCount(&count);
        for (UINT i = 0; i < count; ++i) {
            IMMDevice* device = nullptr;
            if (FAILED(collection->Item(i, &device))) continue;
            LPWSTR raw_id = nullptr;
            if (SUCCEEDED(device->GetId(&raw_id)) && raw_id) {
                CachedDevice cached{raw_id, nullptr};
                CoTaskMemFree(raw_id);
                device->Activate(__uuidof(IAudioMeterInformation), CLSCTX_ALL, nullptr, (void**)&cached.meter);
                g_cache_devices.push_back(cached);
            }
            if (flow == eRender) {
                IAudioSessionManager2* manager = nullptr;
                if (SUCCEEDED(device->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, (void**)&manager))) {
                    IAudioSessionEnumerator* sessions = nullptr;
                    if (SUCCEEDED(manager->GetSessionEnumerator(&sessions))) {
                        int total = 0;
                        if (SUCCEEDED(sessions->GetCount(&total))) {
                            for (int j = 0; j < total; ++j) {
                                IAudioSessionControl* control = nullptr;
                                if (FAILED(sessions->GetSession(j, &control))) continue;
                                IAudioSessionControl2* control2 = nullptr;
                                DWORD pid = 0;
                                if (SUCCEEDED(control->QueryInterface(__uuidof(IAudioSessionControl2), (void**)&control2))) {
                                    control2->GetProcessId(&pid);
                                    control2->Release();
                                }
                                if (pid != 0) {
                                    CachedSession cached{pid, nullptr, nullptr};
                                    control->QueryInterface(__uuidof(IAudioMeterInformation), (void**)&cached.meter);
                                    control->QueryInterface(__uuidof(ISimpleAudioVolume), (void**)&cached.volume);
                                    g_cache_sessions.push_back(cached);
                                }
                                control->Release();
                            }
                        }
                        sessions->Release();
                    }
                    manager->Release();
                }
            }
            device->Release();
        }
        collection->Release();
    }
    enumerator->Release();

    if (session_count) *session_count = (unsigned long)g_cache_sessions.size();
    if (device_count) *device_count = (unsigned long)g_cache_devices.size();
    return S_OK;
}

__declspec(dllexport) unsigned long audio_cache_session_pid(unsigned long index) {
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    return index < g_cache_sessions.size() ? g_cache_sessions[index].pid : 0;
}

// Returned pointer stays valid until the next audio_cache_rebuild call.
__declspec(dllexport) const wchar_t* audio_cache_device_id(unsigned long index) {
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    return index < g_cache_devices.size() ? g_cache_devices[index].id.c_str() : nullptr;
}

__declspec(dllexport) void audio_cache_read_peaks(float* session_peaks, unsigned long session_cap, float* device_peaks, unsigned long device_cap) {
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    drain_monitor_locked();
    for (unsigned long i = 0; i < session_cap; ++i) {
        float peak = 0.0f;
        if (i < g_cache_sessions.size() && g_cache_sessions[i].meter) g_cache_sessions[i].meter->GetPeakValue(&peak);
        session_peaks[i] = peak;
    }
    for (unsigned long i = 0; i < device_cap; ++i) {
        float peak = 0.0f;
        if (i < g_cache_devices.size() && g_cache_devices[i].meter) g_cache_devices[i].meter->GetPeakValue(&peak);
        device_peaks[i] = peak;
    }
}

// Returns S_OK when at least one cached session matched, S_FALSE otherwise.
__declspec(dllexport) long audio_cache_set_process_volume(unsigned long pid, float level, int muted) {
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    float clamped = std::max(0.0f, std::min(1.0f, level));
    bool found = false;
    for (auto& session : g_cache_sessions) {
        if (session.pid != pid || !session.volume) continue;
        session.volume->SetMasterVolume(clamped, nullptr);
        session.volume->SetMute(muted ? TRUE : FALSE, nullptr);
        found = true;
    }
    return found ? S_OK : S_FALSE;
}

// Opens a silent shared-mode capture stream so the endpoint peak meter reports
// live microphone levels. Pass null/empty to stop monitoring.
__declspec(dllexport) long audio_monitor_capture(const wchar_t* device_id, wchar_t** error) {
    if (error) *error = nullptr;
    std::lock_guard<std::mutex> lock(g_cache_mutex);
    std::wstring wanted = device_id ? device_id : L"";
    if (wanted == g_monitor_id && (wanted.empty() || g_monitor_client)) return S_OK;
    monitor_stop_locked();
    if (wanted.empty()) return S_OK;

    HRESULT hr = ensure_com();
    if (FAILED(hr)) { set_error(error, L"Could not initialize COM", hr); return hr; }

    IMMDevice* device = nullptr;
    hr = open_device(wanted.c_str(), &device);
    if (FAILED(hr)) { set_error(error, L"Could not open microphone", hr); return hr; }

    IAudioClient* client = nullptr;
    hr = device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, (void**)&client);
    device->Release();
    if (FAILED(hr)) { set_error(error, L"Could not open microphone stream", hr); return hr; }

    WAVEFORMATEX* format = nullptr;
    hr = client->GetMixFormat(&format);
    if (SUCCEEDED(hr)) {
        hr = client->Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2000000, 0, format, nullptr);
        CoTaskMemFree(format);
    }
    IAudioCaptureClient* capture = nullptr;
    if (SUCCEEDED(hr)) hr = client->GetService(__uuidof(IAudioCaptureClient), (void**)&capture);
    if (SUCCEEDED(hr)) hr = client->Start();
    if (FAILED(hr)) {
        safe_release(capture);
        client->Release();
        set_error(error, L"Could not start microphone level monitor", hr);
        return hr;
    }
    g_monitor_client = client;
    g_monitor_capture = capture;
    g_monitor_id = wanted;
    return S_OK;
}

__declspec(dllexport) void audio_free_string(wchar_t* value) {
    if (value) CoTaskMemFree(value);
}

__declspec(dllexport) void audio_free_devices(DeviceInfo* devices, unsigned long count) {
    if (!devices) return;
    for (unsigned long i = 0; i < count; ++i) {
        CoTaskMemFree(devices[i].id);
        CoTaskMemFree(devices[i].name);
    }
    CoTaskMemFree(devices);
}

__declspec(dllexport) void audio_free_sessions(SessionInfo* sessions, unsigned long count) {
    if (!sessions) return;
    for (unsigned long i = 0; i < count; ++i) {
        CoTaskMemFree(sessions[i].exe);
        CoTaskMemFree(sessions[i].name);
        CoTaskMemFree(sessions[i].device_id);
    }
    CoTaskMemFree(sessions);
}

}
