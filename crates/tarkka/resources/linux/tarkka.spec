# script/package runs this with `version` and `root`, the folder that holds what to install.

# Tarkka is already built, so this turns off the steps rpmbuild has for a program it compiled.
%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

Name: tarkka
Version: %{version}
Release: 1
Summary: Review-first Git client
License: FSL-1.1-ALv2
Vendor: Pensive Software
URL: https://github.com/Pensive-Software/Tarkka
# rpmbuild adds the libraries Tarkka links to. It can't see the two that Tarkka loads as it starts.
Requires: git
Requires: libvulkan.so.1()(64bit)
Requires: libwayland-client.so.0()(64bit)
Recommends: mesa-vulkan-drivers
Recommends: xdg-utils

%description
Tarkka is a Git client built around reviewing changes.

%install
cp -r %{root}/usr %{buildroot}/

%files
/usr/bin/tarkka
/usr/share/applications/tarkka.desktop
/usr/share/icons/hicolor/scalable/apps/tarkka.svg
/usr/share/tarkka
%license /usr/share/doc/tarkka/copyright
