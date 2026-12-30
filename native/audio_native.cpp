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
#include <algorithm>
#include <string>
#include <vector>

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
};

struct SessionInfo {
    unsigned long process_id;
    wchar_t* name;
    wchar_t* device_id;
};

static const wchar_t* kPrefix = L"\\\\?\\SWD#MMDEVAPI#";
static const wchar_t* kSuffix = L"#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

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

static std::wstring process_name(DWORD id) {
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id);
    if (!process) return L"Process " + std::to_wstring(id);
    wchar_t path[MAX_PATH];
    DWORD size = MAX_PATH;
    std::wstring result;
    if (QueryFullProcessImageNameW(process, 0, path, &size)) {
        std::wstring full(path, size);
        size_t slash = full.find_last_of(L"\\/");
        result = slash == std::wstring::npos ? full : full.substr(slash + 1);
    }
    CloseHandle(process);
    return result.empty() ? L"Process " + std::to_wstring(id) : result;
}

static std::wstring error_message(const wchar_t* prefix, HRESULT hr) {
    wchar_t buffer[128];
    swprintf_s(buffer, L"%s (0x%08lX)", prefix, (unsigned long)hr);
    return buffer;
}

static HRESULT get_policy(IAudioPolicyConfig21H2** policy) {
    *policy = nullptr;
    HSTRING name = nullptr;
    const wchar_t* class_name = L"Windows.Media.Internal.AudioPolicyConfig";
    HRESULT hr = WindowsCreateString(class_name, (UINT32)wcslen(class_name), &name);
    if (FAILED(hr)) return hr;
    GUID iid = {0xab3d4648, 0xe242, 0x459f, {0xb0, 0x2f, 0x54, 0x1c, 0x70, 0x30, 0x63, 0x24}};
    HMODULE combase = LoadLibraryW(L"combase.dll");
    if (!combase) {
        WindowsDeleteString(name);
        return HRESULT_FROM_WIN32(GetLastError());
    }
    typedef HRESULT (WINAPI *RoGetActivationFactoryFn)(HSTRING, REFIID, void**);
    RoGetActivationFactoryFn activate = (RoGetActivationFactoryFn)GetProcAddress(combase, "RoGetActivationFactory");
    if (!activate) {
        FreeLibrary(combase);
        WindowsDeleteString(name);
        return E_FAIL;
    }
    hr = activate(name, iid, (void**)policy);
    FreeLibrary(combase);
    WindowsDeleteString(name);
    return hr;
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

static void enumerate_endpoints(
    IMMDeviceEnumerator* enumerator,
    EDataFlow flow,
    unsigned char is_capture,
    IAudioPolicyConfig21H2* policy,
    std::vector<DeviceInfo>& device_list,
    std::vector<SessionInfo>& session_list
) {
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
        device_list.push_back({copy_string(id.c_str()), copy_string(name.c_str()), is_capture});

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
                            LPWSTR display = nullptr;
                            std::wstring session_name = process_name(process);
                            if (SUCCEEDED(control2->GetDisplayName(&display)) && display && *display) {
                                session_name = display;
                            }
                            if (display) CoTaskMemFree(display);
                            std::wstring route;
                            get_route(policy, process, &route);
                            session_list.push_back({
                                process,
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

__declspec(dllexport) long audio_refresh(
    DeviceInfo** devices_out,
    unsigned long* device_count_out,
    SessionInfo** sessions_out,
    unsigned long* session_count_out,
    wchar_t** error
) {
    if (error) *error = nullptr;
    *devices_out = nullptr;
    *device_count_out = 0;
    *sessions_out = nullptr;
    *session_count_out = 0;

    HRESULT hr = ensure_com();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not initialize COM", hr).c_str());
        return hr;
    }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Windows per-application audio routing is unavailable", hr).c_str());
        return hr;
    }

    IMMDeviceEnumerator* enumerator = nullptr;
    hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator));
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not enumerate Windows audio devices", hr).c_str());
        release_policy(policy);
        return hr;
    }

    std::vector<DeviceInfo> device_list;
    std::vector<SessionInfo> session_list;
    enumerate_endpoints(enumerator, eRender, 0, policy, device_list, session_list);
    enumerate_endpoints(enumerator, eCapture, 1, nullptr, device_list, session_list);

    enumerator->Release();
    release_policy(policy);

    DeviceInfo* device_array = (DeviceInfo*)CoTaskMemAlloc(device_list.size() * sizeof(DeviceInfo));
    SessionInfo* session_array = (SessionInfo*)CoTaskMemAlloc(session_list.size() * sizeof(SessionInfo));
    if ((!device_array && !device_list.empty()) || (!session_array && !session_list.empty())) {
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

__declspec(dllexport) long audio_read_route(unsigned long process, wchar_t** device_id_out, wchar_t** error) {
    if (device_id_out) *device_id_out = nullptr;
    if (error) *error = nullptr;
    if (!device_id_out) return E_POINTER;

    HRESULT hr = ensure_com();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not initialize COM", hr).c_str());
        return hr;
    }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Windows per-application audio routing is unavailable", hr).c_str());
        return hr;
    }

    std::wstring id;
    hr = get_route(policy, process, &id);
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not read the persisted audio route", hr).c_str());
        release_policy(policy);
        return hr;
    }
    *device_id_out = id.empty() ? nullptr : copy_string(id.c_str());
    release_policy(policy);
    return S_OK;
}

__declspec(dllexport) long audio_route(unsigned long process, const wchar_t* id, wchar_t** error) {
    if (error) *error = nullptr;
    if (!id || !*id) {
        if (error) *error = copy_string(L"Missing audio device ID.");
        return E_INVALIDARG;
    }

    HRESULT hr = ensure_com();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not initialize COM", hr).c_str());
        return hr;
    }

    IAudioPolicyConfig21H2* policy = nullptr;
    hr = get_policy(&policy);
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Windows per-application audio routing is unavailable", hr).c_str());
        return hr;
    }

    std::wstring full(id);
    const std::wstring prefix(kPrefix);
    const std::wstring suffix(kSuffix);
    if (full.rfind(prefix, 0) != 0) full = prefix + full;
    if (full.size() < suffix.size() || full.compare(full.size() - suffix.size(), suffix.size(), suffix) != 0) full += suffix;

    HSTRING route = nullptr;
    hr = WindowsCreateString(full.c_str(), (UINT32)full.size(), &route);
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not prepare the audio route", hr).c_str());
        release_policy(policy);
        return hr;
    }

    hr = policy->lpVtbl->SetPersistedDefaultAudioEndpoint(policy, process, 0, 1, route);
    if (SUCCEEDED(hr)) hr = policy->lpVtbl->SetPersistedDefaultAudioEndpoint(policy, process, 0, 0, route);
    WindowsDeleteString(route);
    release_policy(policy);

    if (FAILED(hr) && error) *error = copy_string(error_message(L"Windows refused the route change", hr).c_str());
    return hr;
}

__declspec(dllexport) long audio_set_device_volume(const wchar_t* device_id, float level, int muted, wchar_t** error) {
    if (error) *error = nullptr;
    if (!device_id || !*device_id) {
        if (error) *error = copy_string(L"Missing device ID.");
        return E_INVALIDARG;
    }

    HRESULT hr = ensure_com();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not initialize COM", hr).c_str());
        return hr;
    }

    IMMDeviceEnumerator* enumerator = nullptr;
    hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator));
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not create device enumerator", hr).c_str());
        return hr;
    }

    IMMDevice* device = nullptr;
    hr = enumerator->GetDevice(device_id, &device);
    enumerator->Release();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not open audio device", hr).c_str());
        return hr;
    }

    IAudioEndpointVolume* endpoint_vol = nullptr;
    hr = device->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr, (void**)&endpoint_vol);
    device->Release();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not access device volume", hr).c_str());
        return hr;
    }

    float clamped = std::max(0.0f, std::min(1.0f, level));
    hr = endpoint_vol->SetMasterVolumeLevelScalar(clamped, nullptr);
    if (SUCCEEDED(hr)) {
        hr = endpoint_vol->SetMute(muted ? TRUE : FALSE, nullptr);
    }
    endpoint_vol->Release();
    if (FAILED(hr) && error) *error = copy_string(error_message(L"Could not set device volume", hr).c_str());
    return hr;
}

__declspec(dllexport) long audio_set_process_volume(unsigned long process_id, float level, int muted, wchar_t** error) {
    if (error) *error = nullptr;
    HRESULT hr = ensure_com();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not initialize COM", hr).c_str());
        return hr;
    }

    IMMDeviceEnumerator* enumerator = nullptr;
    hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&enumerator));
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not create device enumerator", hr).c_str());
        return hr;
    }

    IMMDeviceCollection* collection = nullptr;
    hr = enumerator->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &collection);
    enumerator->Release();
    if (FAILED(hr)) {
        if (error) *error = copy_string(error_message(L"Could not enumerate output devices", hr).c_str());
        return hr;
    }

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
                                ISimpleAudioVolume* simple_vol = nullptr;
                                if (SUCCEEDED(control->QueryInterface(__uuidof(ISimpleAudioVolume), (void**)&simple_vol))) {
                                    simple_vol->SetMasterVolume(clamped, nullptr);
                                    simple_vol->SetMute(muted ? TRUE : FALSE, nullptr);
                                    simple_vol->Release();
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
        CoTaskMemFree(sessions[i].name);
        CoTaskMemFree(sessions[i].device_id);
    }
    CoTaskMemFree(sessions);
}

}
