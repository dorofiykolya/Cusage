cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.4.2"
  sha256 arm:   "83eaf614fa23ef9953b9e0482f45a7640886ea5c5d686b48daa8a72db4d97ffd",
         intel: "85847755f50ae1aa958fc8a967b76572e4a72e510cd3fb88c641e946f0a8d34e"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
