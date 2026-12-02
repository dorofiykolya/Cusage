cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.2.1"
  sha256 arm:   "dc79dc344716b82ab6210e2504f20219b4c92589d40f8a3d5a184cb388ac6c3f",
         intel: "a0203a20e06c1e63d81ca6540990fe164752fec4ee19cbc8d7339013749eebae"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
