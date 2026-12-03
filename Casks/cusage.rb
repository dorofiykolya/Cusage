cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.9.2"
  sha256 arm:   "1df6eb4273689e24bd524877b75d3df2ceaa41b5d55d0d723bd92f9afe2298a3",
         intel: "84df5396e12600a522be46d199462a7277043ad6804905da3eecd6a00c9d7985"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
