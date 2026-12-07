#pragma once
#include "MainWindow.g.h"
#include "Data/ApiClient.h"
#include "Infrastructure/RustCore.h"
#include "Infrastructure/SecretChat.h"
#include <set>
namespace winrt::TEKtalk::implementation {
struct MainWindow : MainWindowT<MainWindow> {
    MainWindow();
private:
    tektalk::ApiClient api_; tektalk::RustCore core_; std::optional<tektalk::Tokens> tokens_; bool register_mode_{}; winrt::hstring challenge_;
    Microsoft::UI::Xaml::Controls::Grid root_{nullptr},content_{nullptr}; Microsoft::UI::Xaml::Controls::TextBox phone_{nullptr},name_{nullptr},question_{nullptr},answer_{nullptr},conversation_{nullptr},recipient_{nullptr},draft_{nullptr}; Microsoft::UI::Xaml::Controls::PasswordBox password_{nullptr}; Microsoft::UI::Xaml::Controls::TextBlock status_{nullptr}; Microsoft::UI::Xaml::Controls::ListView messages_{nullptr}; std::vector<Microsoft::UI::Xaml::Controls::Button> tabs_;
    std::shared_ptr<tektalk::SecretChat> secretService_;
    bool secretBusy_{};
    std::set<std::wstring> secretConversations_;
    Microsoft::UI::Xaml::Controls::ToggleSwitch secretMode_{nullptr},secretGroup_{nullptr};
    Microsoft::UI::Xaml::Controls::TextBox secretMembers_{nullptr};
    winrt::Windows::Foundation::IAsyncAction RegisterSecret();
    winrt::Windows::Foundation::IAsyncAction EnableSecret();
    bool IsSecret() const;
    void ShowAuth();void ShowHost();void ShowMessage();void ShowAI();void ShowMe();
    void SelectTab(uint32_t index);
    struct RecentChat { winrt::hstring id,recipient,preview; };
    std::vector<RecentChat> recent_;
    uint32_t activeTab_{};
    Microsoft::UI::Xaml::Controls::StackPanel sidebarContent_{nullptr};
    Microsoft::UI::Xaml::Controls::Grid messageContent_{nullptr};
    void ShowSidebar(uint32_t index);
    void RememberConversation(winrt::hstring const& preview);
    void AppendMessage(winrt::hstring const& body,bool mine);
    static Microsoft::UI::Xaml::Media::Brush Brush(wchar_t const* key);
    static void Primary(Microsoft::UI::Xaml::Controls::Button const& button);
    winrt::Windows::Foundation::IAsyncAction SubmitAuth();winrt::Windows::Foundation::IAsyncAction StartQrLogin();winrt::Windows::Foundation::IAsyncAction LoadMessages();winrt::Windows::Foundation::IAsyncAction SendMessage();
    static Microsoft::UI::Xaml::Controls::TextBlock Text(winrt::hstring const&,double=14,bool=false);
};
}
namespace winrt::TEKtalk::factory_implementation {
struct MainWindow : MainWindowT<MainWindow, implementation::MainWindow> {};
}
