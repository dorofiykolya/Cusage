cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.4.1"
  sha256 arm:   "e878a97ff7022ec732905fe7d6310a1454a13aafc265db59c77cbb611b9a1f0f",
         intel: "f7103df3ed38aaa01fdbdffe9c0a69ef6356951829fefde14060938b89f6943b"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
