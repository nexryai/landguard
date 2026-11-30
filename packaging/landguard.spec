Name:           landguard
Version:        %{landguard_version}
Release:        1
Summary:        Profile-based Landlock application launcher
License:        MIT
URL:            https://github.com/nexryai/landguard
Source0:        landguard
Source1:        LICENSE

%description
Apply a filesystem access policy to a Linux application using Landlock.

%prep
%setup -c -T
cp %{SOURCE1} LICENSE

%install
install -Dm0755 %{SOURCE0} %{buildroot}%{_bindir}/landguard
install -d %{buildroot}%{_sysconfdir}/landguard/rules.d

%files
%license LICENSE
%{_bindir}/landguard
%dir %{_sysconfdir}/landguard
%dir %{_sysconfdir}/landguard/rules.d
