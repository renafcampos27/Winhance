#include <initializer_list>
// Check only the supplied study window. No input injection or interaction with other applications.
#include <windows.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <cstdio>
using Microsoft::WRL::ComPtr;
int wmain(int argc, wchar_t** argv) {
    if (argc != 2 || FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED))) return 1;
    ComPtr<IUIAutomation> client;
    if (FAILED(CoCreateInstance(CLSID_CUIAutomation,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&client)))) return 2;
    ComPtr<IUIAutomationElement> root;
    if (FAILED(client->ElementFromHandle((HWND)_wcstoui64(argv[1],nullptr,10),&root))) return 3;
    SetConsoleOutputCP(CP_UTF8);
    for(auto type : {UIA_EditControlTypeId,UIA_ListControlTypeId,UIA_ListItemControlTypeId}) {
        VARIANT v{}; v.vt=VT_I4; v.lVal=type;
        ComPtr<IUIAutomationCondition> condition;
        if(FAILED(client->CreatePropertyCondition(UIA_ControlTypePropertyId,v,&condition))) return 4;
        ComPtr<IUIAutomationElement> el;
        root->FindFirst(TreeScope_Descendants,condition.Get(),&el);
        if (!el) {printf("%d missing\n",type);continue;}
        BSTR name=nullptr; BOOL focus=FALSE;
        el->get_CurrentName(&name);
        el->get_CurrentIsKeyboardFocusable(&focus);
        char buffer[400]{};
        if (name) WideCharToMultiByte(CP_UTF8,0,name,-1,buffer,sizeof(buffer),nullptr,nullptr);
        ComPtr<IUnknown> pattern;
        el->GetCurrentPattern(type==UIA_EditControlTypeId?UIA_ValuePatternId:
            type==UIA_ListControlTypeId?UIA_SelectionPatternId:UIA_SelectionItemPatternId,&pattern);
        printf("%d name=%s keyboard=%d pattern=%d\n",type,buffer,focus,pattern.Get()!=nullptr);
        SysFreeString(name);
    }
    root.Reset();client.Reset();CoUninitialize();
}

