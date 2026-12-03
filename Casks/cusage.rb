cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.5.0"
  sha256 arm:   "9631bd847f4e4ed7bd5b7f6d40f79a26fed5da86eb73187714169b0348ba6222",
         intel: "0c2425dc90b202a99e8d803049363a037f92a12051782d876a9fca397ed5dbca"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
