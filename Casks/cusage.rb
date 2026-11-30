cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.0"
  sha256 arm:   "b68f6db42950e5483d589d01372a552e120dbf541e9c982fb26d530c986e654c",
         intel: "7c0d89bac72b7e89de7602e75a21cf6b9b29202d63eb7beecadf7679ce67e581"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
