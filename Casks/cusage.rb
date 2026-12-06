cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.14.5"
  sha256 arm:   "9a368cafdf15c7d4f63ce447d252ca7d449d3ae641dc653cce1bfac694111bcc",
         intel: "27187ae04f3172fcf15aa19cd4aa46b24745bf6546904a39a642895226f64594"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
