cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.1"
  sha256 arm:   "a9c8085f7f3a326d6ff5d8de6c9e8ce69bcf8b754d8818794ec18204ddbd6b66",
         intel: "b6a80b0c9d56371514deaea72a152a036234ac1d0079886b960300eef3ad225c"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
