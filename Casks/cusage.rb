cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.9"
  sha256 arm:   "2962df0f866c0d9dc44ccf5eef861bc1d116a9ce7f83f22c92bf80e95c572acc",
         intel: "f2032a8c5556421541cf9a4a1612dc87e575d888c02cd67497f4316427a69b53"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
