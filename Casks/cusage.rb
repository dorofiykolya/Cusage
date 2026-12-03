cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.4.3"
  sha256 arm:   "528ab3db04ead242ba5d0816422e0f0c5b361557609177ed3af65acef3022825",
         intel: "1cfc7df20764b9e318f61c3468c27800e27008c8983ec45069f57b8aecaef325"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
